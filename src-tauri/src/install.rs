use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::i18n;

/// The one place Windows file errors become words: never "os error 3" on screen.
pub fn io_message(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(32) | Some(33) => tr!("O programa está aberto. Feche-o e clique em tentar novamente."),
        Some(2) | Some(3) => tr!("A pasta do jogo não foi encontrada (foi movida, renomeada ou o disco saiu). Escolha a pasta de novo em Configurações."),
        Some(21) | Some(1005) => tr!("O disco da pasta do jogo não está pronto (desconectado?). Conecte-o ou escolha outra pasta em Configurações."),
        Some(39) | Some(112) => i18n::text(DISK_FULL),
        Some(206) => tr!("O caminho ficou longo demais para o Windows. Use uma pasta do jogo mais perto da raiz do disco."),
        _ if e.kind() == std::io::ErrorKind::PermissionDenied => tr!("Sem permissão para gravar na pasta do jogo."),
        _ => e.to_string(),
    }
}

pub const DISK_FULL: &str = /* t */ "Disco cheio. Libere espaço e tente de novo.";
const NOT_A_ZIP: &str = /* t */ "O pacote baixado não é um .zip válido.";
const COMPRESSION: &str = /* t */ "O pacote usa um tipo de compressão que o launcher não abre. Avise o autor do port.";
const LEAVES_FOLDER: &str = /* t */ "O pacote tem um caminho que sai da pasta de destino. Instalação cancelada.";
const UNPACKS_HUGE: &str = /* t */ "O pacote descompacta para um tamanho fora do normal. Instalação cancelada.";
const CORRUPT: &str = /* t */ "O pacote baixado está corrompido ({rel}). Tente de novo para baixar outra vez.";
const TOO_MANY: &str = /* t */ "O pacote tem arquivos demais ({count}). Instalação cancelada.";
const MISSING_EXE: &str = /* t */ "O pacote {name} não tem o {exe}. Tente outra versão.";
const NO_EXE: &str = /* t */ "O pacote não tem nenhum .exe.";
const PAST_SIZE: &str = /* t */ "O pacote passou do tamanho publicado. Download cancelado.";
const HTTP_ERROR: &str = /* t */ "Erro ao baixar: HTTP {code}.";
const INCOMPLETE_KEPT: &str = /* t */ "Download incompleto. Tente de novo: ele continua de onde estava.";
const INCOMPLETE: &str = /* t */ "Download incompleto. Tente de novo.";
const SHA_MISMATCH: &str = /* t */ "O arquivo baixado não confere com o SHA-256 publicado.";

/// The downloaded file itself is bad (not a zip, unsafe paths, too big, missing exe) or the disk is
/// full: only then it is deleted. A file held by a program keeps it for the next try.
pub fn bad_download(error: &str) -> bool {
    [NOT_A_ZIP, COMPRESSION, LEAVES_FOLDER, UNPACKS_HUGE, CORRUPT, TOO_MANY, MISSING_EXE, NO_EXE, PAST_SIZE, DISK_FULL].iter().any(|k| i18n::is(error, k))
}

/// Renames, trying again for a few seconds while another program (antivirus scanning the files just
/// written, Explorer) holds them: Windows answers 5 or 32 meanwhile.
pub fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) && tries < 8 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(250 * tries));
            }
            other => return other,
        }
    }
}

/// Message for a folder swap that failed: denied there means a program holds files of the port.
pub fn swap_message(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(5) => tr!("Um programa (antivírus ou Explorer) está usando arquivos do port. Tente de novo em alguns segundos."),
        _ => io_message(e),
    }
}

/// The download failed in a way that says the published file changed (re-sent or removed on the same tag).
pub fn source_changed(error: &str) -> bool {
    let gone = i18n::Lang::ALL.iter().any(|&l| ["404", "410"].iter().any(|code| error.contains(&i18n::text_in(l, HTTP_ERROR).replace("{code}", code))));
    gone || [SHA_MISMATCH, INCOMPLETE, INCOMPLETE_KEPT].iter().any(|k| i18n::is(error, k))
}

pub fn writable(dir: &Path) -> Result<(), String> {
    let probe = dir.join(".imagic-write-test");
    std::fs::write(&probe, b"").map_err(|e| io_message(&e))?;
    let _ = std::fs::remove_file(probe);
    Ok(())
}

pub fn downloads_dir() -> PathBuf {
    crate::config::storage().downloads.clone()
}

pub fn download_name(port: &str, tag: &str, asset: &str) -> String {
    format!("{port}-{tag}-{asset}")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' })
        .collect()
}

/// Deletes old files of our downloads folder: unfinished `.part` and finished downloads an install never used.
pub fn clean_old_parts(dir: &Path, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > max_age);
        if old && entry.path().is_file() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub fn download_client() -> reqwest::Client {
    download_builder().redirect(crate::cache::redirects(10)).build().expect("download client")
}

pub fn download_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .user_agent(crate::config::user_agent())
        .connect_timeout(Duration::from_secs(20))
}

/// Without a size from the release or the server, no download goes past this.
const MAX_UNKNOWN: u64 = 8 << 30;

/// The size the release (or the server) declared, plus a margin; past it the download stops.
fn download_limit(declared: Option<u64>) -> u64 {
    declared.map_or(MAX_UNKNOWN, |s| s + s / 50 + (1 << 20))
}

const STALL: Duration = Duration::from_secs(60);

pub async fn download(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    size: Option<u64>,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<(), String> {
    if dest.is_file() {
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io_message(&e))?;
    }
    let part = PathBuf::from(format!("{}.part", dest.display()));
    // ETag or Last-Modified of the file the `.part` came from: a resume only appends to that same file.
    let validator = PathBuf::from(format!("{}.part.v", dest.display()));
    let mut attempt = 0;
    loop {
        let mut have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        let since = std::fs::read_to_string(&validator).ok().filter(|v| !v.is_empty());
        if size.is_some_and(|s| have > s) || since.is_none() {
            let _ = std::fs::remove_file(&part);
            have = 0;
        }
        let mut request = client.get(url);
        if let (true, Some(v)) = (have > 0, since) {
            request = request.header("Range", format!("bytes={have}-")).header("If-Range", v);
        }
        let response = match tokio::time::timeout(STALL, request.send()).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => return Err(tr!("Erro ao baixar: sem conexão.")),
            Err(_) => return Err(tr!("O download não respondeu. Tente de novo.")),
        };
        let status = response.status().as_u16();
        // Release downloads redirect to short-lived signed URLs; an expired one answers 401/403.
        if matches!(status, 401 | 403) && attempt < 3 {
            attempt += 1;
            tokio::time::sleep(Duration::from_millis(1500 * attempt)).await;
            continue;
        }
        let append = match status {
            206 => true,
            200 => false,
            416 if size.is_none_or(|s| s == have) && have > 0 => break,
            416 => {
                let _ = std::fs::remove_file(&part);
                attempt += 1;
                if attempt > 3 {
                    return Err(tr!("Erro ao baixar: resposta inválida do servidor."));
                }
                continue;
            }
            code => return Err(i18n::fill(HTTP_ERROR, &[("code", code.to_string())])),
        };
        if !append {
            let strong = crate::cache::header(&response, "etag").filter(|e| !e.starts_with("W/"));
            let _ = std::fs::write(&validator, strong.or_else(|| crate::cache::header(&response, "last-modified")).unwrap_or_default());
        }
        let total = size.or_else(|| response.content_length().map(|l| if append { l + have } else { l }));
        let limit = download_limit(total);
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(&part)
            .map_err(|e| io_message(&e))?;
        let mut done = if append { have } else { 0 };
        let mut stream = response.bytes_stream();
        let mut last = Instant::now();
        progress(done, total);
        loop {
            match tokio::time::timeout(STALL, stream.next()).await {
                Err(_) => return Err(tr!("O download parou de responder. Tente de novo: ele continua de onde estava.")),
                Ok(None) => break,
                Ok(Some(Err(_))) => return Err(tr!("Erro ao baixar: a conexão caiu. Tente de novo: ele continua de onde estava.")),
                Ok(Some(Ok(chunk))) => {
                    done += chunk.len() as u64;
                    if done > limit {
                        drop(file);
                        let _ = std::fs::remove_file(&part);
                        return Err(i18n::text(PAST_SIZE));
                    }
                    file.write_all(&chunk).map_err(|e| io_message(&e))?;
                    if last.elapsed() >= Duration::from_millis(100) {
                        progress(done, total);
                        last = Instant::now();
                    }
                }
            }
        }
        progress(done, total);
        // Without a size from the release (GitLab, Codeberg), the server's own length is the check.
        if size.is_none() && total.is_some_and(|t| t != done) {
            return Err(i18n::text(INCOMPLETE_KEPT));
        }
        break;
    }
    let _ = std::fs::remove_file(&validator);
    std::fs::rename(&part, dest).map_err(|e| io_message(&e))
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn verify(path: &Path, size: Option<u64>, sha256: Option<&str>) -> Result<(), String> {
    let fail = |message: &str| {
        let _ = std::fs::remove_file(path);
        Err(message.to_string())
    };
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size.is_some_and(|s| s != len) {
        return fail(&i18n::text(INCOMPLETE));
    }
    if let Some(expected) = sha256 {
        if !sha256_file(path).map_err(|e| e.to_string())?.eq_ignore_ascii_case(expected) {
            return fail(&i18n::text(SHA_MISMATCH));
        }
    }
    Ok(())
}

fn normalized(path: &Path) -> String {
    path.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

const MAX_ENTRIES: usize = 50_000;

fn zip_error(e: zip::result::ZipError) -> String {
    match e {
        zip::result::ZipError::UnsupportedArchive(_) => i18n::text(COMPRESSION),
        _ => i18n::text(NOT_A_ZIP),
    }
}

/// What a zip may unpack to: 50 times its own size, between 1 GB and 64 GB. A zip bomb (a few MB of
/// zeros declaring 40 GB) is refused before anything is written.
fn unpack_limit(zip_len: u64) -> u64 {
    zip_len.saturating_mul(50).clamp(1 << 30, 64 << 30)
}

/// Name and "is a folder" of every entry, refused before anything is written when one leaves the
/// destination or the whole unpacks to an absurd size.
pub fn zip_entries(archive: &mut zip::ZipArchive<std::fs::File>, zip_len: u64) -> Result<Vec<(String, bool)>, String> {
    let mut entries = Vec::new();
    let mut unpacked: u64 = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(zip_error)?;
        let Some(path) = entry.enclosed_name() else {
            return Err(i18n::text(LEAVES_FOLDER));
        };
        unpacked = unpacked.saturating_add(entry.size());
        entries.push((normalized(&path), entry.is_dir()));
    }
    if unpacked > unpack_limit(zip_len) {
        return Err(i18n::text(UNPACKS_HUGE));
    }
    Ok(entries)
}

/// Never more than the size the zip declared for this entry, with its CRC checked.
pub fn copy_entry<R: std::io::Read>(entry: &mut zip::read::ZipFile<'_, R>, out: &mut impl std::io::Write, rel: &str) -> Result<(), String> {
    use std::io::Read;
    let declared = entry.size();
    // Sem código do Windows o erro é do próprio zip (dado quebrado): começa com "O pacote", então o arquivo baixado é apagado.
    let corrupt = |e: std::io::Error| match e.raw_os_error() {
        Some(_) => io_message(&e),
        None => i18n::fill(CORRUPT, &[("rel", rel.to_string())]),
    };
    std::io::copy(&mut (&mut *entry).take(declared), out).map_err(corrupt)?;
    // Uma leitura além do tamanho declarado faz o zip conferir o CRC, que o `take` acima pularia.
    if entry.read(&mut [0u8; 1]).map_err(corrupt)? > 0 {
        return Err(i18n::fill(CORRUPT, &[("rel", rel.to_string())]));
    }
    Ok(())
}

pub fn extract(zip_path: &Path, dest: &Path, exe_names: &[String], clean_dirs: &[String]) -> Result<String, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| io_message(&e))?;
    let zip_len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut archive = zip::ZipArchive::new(file).map_err(|_| i18n::text(NOT_A_ZIP))?;
    if archive.len() > MAX_ENTRIES {
        return Err(i18n::fill(TOO_MANY, &[("count", archive.len().to_string())]));
    }
    let entries = zip_entries(&mut archive, zip_len)?;
    let top = single_top(&entries, exe_names);
    let strip = |p: &str| -> Option<String> {
        match &top {
            Some(t) => p.strip_prefix(t.as_str()).and_then(|r| r.strip_prefix('/')).filter(|r| !r.is_empty()).map(String::from),
            None => Some(p.to_string()),
        }
    };
    let entries: Vec<(String, bool)> = entries.iter().filter_map(|(p, dir)| Some((strip(p)?, *dir))).collect();
    let exe_files: Vec<&String> =
        entries.iter().filter(|(p, dir)| !dir && p.to_ascii_lowercase().ends_with(".exe")).map(|(p, _)| p).collect();
    // The exact path first, anywhere in the zip; only then a path ending in it ("bin/yotikz.exe"
    // listed first must not win over "Yotikz.exe").
    let wanted = exe_names.iter().find_map(|name| {
        let n = name.replace('\\', "/").to_ascii_lowercase();
        exe_files
            .iter()
            .find(|p| p.to_ascii_lowercase() == n)
            .or_else(|| exe_files.iter().find(|p| p.to_ascii_lowercase().ends_with(&format!("/{n}"))))
    });
    let exe = match (wanted, exe_names.is_empty()) {
        (Some(p), _) => (*p).clone(),
        (None, false) => {
            let name = zip_path.file_name().unwrap_or_default().to_string_lossy();
            return Err(i18n::fill(MISSING_EXE, &[("name", name.to_string()), ("exe", exe_names[0].clone())]));
        }
        (None, true) => exe_files
            .iter()
            .min_by_key(|p| p.matches('/').count())
            .map(|p| (*p).clone())
            .ok_or_else(|| i18n::text(NO_EXE))?,
    };
    std::fs::create_dir_all(dest).map_err(|e| io_message(&e))?;
    for dir in clean_dirs {
        let prefix = format!("{}/", dir.replace('\\', "/").to_ascii_lowercase());
        let fresh: Vec<String> = entries.iter().map(|(p, _)| p.to_ascii_lowercase()).filter(|p| p.starts_with(&prefix)).collect();
        if let Ok(old) = std::fs::read_dir(dest.join(dir)) {
            for f in old.flatten().filter(|f| f.path().is_file()) {
                let rel = format!("{prefix}{}", f.file_name().to_string_lossy().to_ascii_lowercase());
                if !fresh.contains(&rel) {
                    let _ = std::fs::remove_file(f.path());
                }
            }
        }
    }
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(zip_error)?;
        let Some(rel) = entry.enclosed_name().and_then(|p| strip(&normalized(&p))) else { continue };
        let target = dest.join(rel.replace('/', "\\"));
        if entry.is_dir() {
            std::fs::create_dir_all(&target).map_err(|e| io_message(&e))?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| io_message(&e))?;
        }
        let mut out = std::fs::File::create(&target).map_err(|e| io_message(&e))?;
        copy_entry(&mut entry, &mut out, &rel)?;
    }
    Ok(exe)
}

/// The one folder every entry sits in ("Palmline-2026.12.22/"), when the zip has it: its name changes
/// each version, so it is left out and the port's files land straight in the port folder. Kept when
/// the manifest's exe path starts with it (`bin/x.exe` in a zip that only has `bin/`).
fn single_top(entries: &[(String, bool)], exe_names: &[String]) -> Option<String> {
    let first = entries.iter().find(|(p, dir)| !dir && p.contains('/'))?.0.split('/').next()?.to_string();
    let inside = |p: &str| p.strip_prefix(first.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('/'));
    let named = exe_names.iter().any(|n| n.replace('\\', "/").split('/').next().is_some_and(|c| n.contains(['/', '\\']) && c.eq_ignore_ascii_case(&first)));
    (entries.iter().all(|(p, _)| inside(p)) && !named).then_some(first)
}

/// Files the port's author shipped, written next to the port after each install. User files
/// (config, saves, mods) also carry the author's hash, so an update can tell an edited file apart.
pub const RECORD: &str = ".imagic-install.txt";
pub const STAGING: &str = ".imagic-instalando";

/// Deletes `<port>.new` left by a launcher closed in the middle of an install: only that sibling of
/// the port folder, and only when it carries our mark.
pub fn clean_staged(dest: &Path) {
    let staged = sibling(dest, "new");
    if staged.join(STAGING).is_file() {
        let _ = std::fs::remove_dir_all(&staged);
    }
}
/// Names the launcher gives to the copies of a port folder kept beside it.
pub const BESIDE: &[&str] = &["old", "old-prev", "new", "swap", "trash"];

/// Power lost between the two renames of a swap: the port folder is gone and the one in use waits
/// beside it. Puts it back, so the recorded version matches. Only with proof of a swap: `<port>.swap`,
/// or a finished `<port>.new` (without our mark). A folder the person deleted never comes back.
pub fn recover(dest: &Path) {
    if dest.exists() {
        return;
    }
    let beside = |s: &str| Some(sibling(dest, s)).filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !is_link(&m)));
    let finished = beside("new").is_some_and(|n| !n.join(STAGING).exists());
    let used = beside("swap").or_else(|| finished.then(|| beside("old").or_else(|| beside("trash"))).flatten());
    if used.is_some_and(|u| std::fs::rename(u, dest).is_ok()) {
        if let (None, Some(prev)) = (beside("old"), beside("old-prev")) {
            let _ = std::fs::rename(prev, sibling(dest, "old"));
        }
    }
}

const KEEP_EXT: &[&str] = &["ini", "cfg", "toml", "yaml", "yml", "sav", "txt"];
pub const KEEP_DIRS: &[&str] = &["mods", "data", "saves", "save", "savedata"];

fn user_file(rel: &str, keep_dirs: &[String]) -> bool {
    let rel = rel.to_ascii_lowercase();
    let ext = rel.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    KEEP_EXT.contains(&ext)
        // The 6M the person put in the port: never dropped or swapped for an older copy.
        || crate::sixm_port::ours(rel.rsplit('/').next().unwrap_or(&rel))
        || KEEP_DIRS.iter().map(|d| d.to_string()).chain(keep_dirs.iter().map(|d| d.replace('\\', "/").to_ascii_lowercase())).any(|d| rel.starts_with(&format!("{d}/")))
}

fn files_below(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(rel) = p.strip_prefix(root) {
                out.push(normalized(rel));
            }
        }
    }
    out
}

type Record = std::collections::HashMap<String, Option<String>>;

fn read_record(dir: &Path) -> Option<Record> {
    let text = std::fs::read_to_string(dir.join(RECORD)).ok()?;
    Some(
        text.lines()
            .filter(|l| !l.is_empty())
            .map(|l| match l.split_once('\t') {
                Some((p, h)) => (p.to_ascii_lowercase(), Some(h.to_string())),
                None => (l.to_ascii_lowercase(), None),
            })
            .collect(),
    )
}

/// The author's files of an install, as listed in `dir` (lowercase, `/`); empty for old installs.
pub fn recorded_files(dir: &Path) -> std::collections::HashSet<String> {
    read_record(dir).map(|r| r.into_keys().collect()).unwrap_or_default()
}

fn binary(rel: &str) -> bool {
    let rel = rel.to_ascii_lowercase();
    [".exe", ".dll", ".asi"].iter().any(|e| rel.ends_with(e))
}

fn write_record(dir: &Path, keep_dirs: &[String]) -> Result<(), String> {
    let mut lines: Vec<String> = files_below(dir)
        .into_iter()
        .filter(|rel| rel != RECORD && rel != STAGING)
        // Programs and libraries carry their hash too, so "Jogar" can tell one was swapped.
        .map(|rel| match user_file(&rel, keep_dirs) || binary(&rel) {
            true => format!("{rel}\t{}", sha256_file(&dir.join(&rel)).unwrap_or_default()),
            false => rel,
        })
        .collect();
    lines.sort();
    std::fs::write(dir.join(RECORD), lines.join("\n")).map_err(|e| io_message(&e))
}

/// Programs and libraries of the port whose hash no longer matches the one recorded at install
/// (only files that are still there; a missing one is no threat). Old installs without hashes: none.
pub fn changed_binaries(dir: &Path) -> Vec<String> {
    let Some(record) = read_record(dir) else { return vec![] };
    let mut changed: Vec<String> = record
        .iter()
        .filter(|(rel, hash)| binary(rel) && hash.as_deref().is_some_and(|h| !h.is_empty()))
        .filter(|(rel, hash)| sha256_file(&dir.join(rel)).is_ok_and(|now| Some(now.as_str()) != hash.as_deref()))
        .map(|(rel, _)| rel.clone())
        .collect();
    changed.sort();
    changed
}

/// The folder an older install kept the port in (`Palmline-2026.12.22/`, from a zip with a top
/// folder), when `exe` is not straight in `dir` but inside one of its folders.
fn top_holding(dir: &Path, exe: &str) -> Option<String> {
    if exe.is_empty() || dir.join(exe).is_file() {
        return None;
    }
    std::fs::read_dir(dir).ok()?.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).find(|n| dir.join(n).join(exe).is_file())
}

/// Copies from `from` into `to` what belongs to the user: files the port or the user created
/// (saves, logs, runtimes, mods) and config files the user edited. An author file the user never
/// touched is left behind, so the version in `to` wins. `exe` (relative, valid on one side) tells
/// when one side keeps the port inside a top folder: the user's files move to the other layout.
fn carry(from: &Path, to: &Path, clean_dirs: &[String], keep_dirs: &[String], exe: &str) -> Result<(), String> {
    let record = read_record(from);
    let cleaned: Vec<String> = clean_dirs.iter().map(|d| format!("{}/", d.replace('\\', "/").to_ascii_lowercase())).collect();
    let (strip, add) = (top_holding(from, exe).map(|t| format!("{t}/")), top_holding(to, exe));
    for rel in files_below(from) {
        let lower = rel.to_ascii_lowercase();
        if rel == RECORD || rel == STAGING || cleaned.iter().any(|c| lower.starts_with(c)) {
            continue;
        }
        let moved = match (&strip, &add) {
            (Some(t), _) => rel.strip_prefix(t.as_str()).unwrap_or(&rel).to_string(),
            (None, Some(t)) => format!("{t}/{rel}"),
            _ => rel.clone(),
        };
        let src = from.join(&rel);
        let dst = to.join(&moved);
        let keep = user_file(&rel, keep_dirs);
        let copy = match record.as_ref().and_then(|r| r.get(&lower)) {
            Some(author) => keep && author.as_deref() != Some(sha256_file(&src).unwrap_or_default().as_str()),
            None => keep || !dst.exists(),
        };
        if copy {
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).map_err(|e| io_message(&e))?;
            }
            std::fs::copy(&src, &dst).map_err(|e| io_message(&e))?;
            // A mod is on or off, never both: the state in use wins over the one in the other version.
            let twin = match moved.strip_suffix(crate::mods::OFF) {
                Some(on) => on.to_string(),
                None => format!("{moved}{}", crate::mods::OFF),
            };
            let _ = std::fs::remove_file(to.join(twin));
        }
    }
    Ok(())
}

/// Bytes of the port folder that an update copies over again: everything but what the author shipped.
pub fn carried_size(dir: &Path) -> u64 {
    let author = recorded_files(dir);
    crate::space::walk(dir).iter().filter(|(rel, _)| !author.contains(&rel.to_string_lossy().replace('\\', "/").to_ascii_lowercase())).map(|(_, m)| m.len()).sum()
}

/// Deletes a folder of ours whole or not at all from the outside: first renamed aside, so a file held
/// by a program stops it before anything goes.
pub fn discard(dir: &Path, trash: &Path) -> Result<(), String> {
    remove_dir(trash)?;
    rename(dir, trash).map_err(|e| swap_message(&e))?;
    remove_dir(trash)
}

fn sibling(dir: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}.{suffix}", dir.display()))
}

fn remove_dir(dir: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io_message(&e)),
        _ => Ok(()),
    }
}

/// Puts `staged` in place of `dest` in one rename. With `keep_old` the replaced folder stays as
/// `<dest>.old` (only the last one, to save disk); otherwise it is deleted. Any failure puts the
/// previous folder back.
fn swap_in(staged: &Path, dest: &Path, keep_old: bool) -> Result<(), String> {
    if !dest.exists() {
        return rename(staged, dest).map_err(|e| swap_message(&e));
    }
    let aside = sibling(dest, if keep_old { "old" } else { "trash" });
    // The version kept for "voltar" is only dropped once the new one is in place.
    let prev = sibling(dest, "old-prev");
    remove_dir(&prev)?;
    if aside.exists() {
        rename(&aside, &prev).map_err(|e| swap_message(&e))?;
    }
    let undo_prev = || {
        if prev.exists() {
            let _ = std::fs::rename(&prev, &aside);
        }
    };
    if let Err(e) = rename(dest, &aside) {
        undo_prev();
        return Err(swap_message(&e));
    }
    if let Err(e) = rename(staged, dest) {
        let _ = rename(&aside, dest);
        undo_prev();
        return Err(swap_message(&e));
    }
    let _ = std::fs::remove_dir_all(&prev);
    if !keep_old {
        let _ = std::fs::remove_dir_all(&aside);
    }
    Ok(())
}

/// Installs a port zip without losing anything: extracts next to the port folder, brings over the
/// user's files, then swaps the folders. `keep_old` keeps the replaced version for "voltar".
pub fn install_zip(zip_path: &Path, dest: &Path, exe_names: &[String], clean_dirs: &[String], keep_dirs: &[String], keep_old: bool) -> Result<String, String> {
    let staged = sibling(dest, "new");
    remove_dir(&staged)?;
    let result = (|| {
        // Marks the folder as ours: one left by a launcher closed mid-install is cleaned at the next start.
        std::fs::create_dir_all(&staged).and_then(|_| std::fs::write(staged.join(STAGING), b"")).map_err(|e| io_message(&e))?;
        let exe = extract(zip_path, &staged, exe_names, &[])?;
        write_record(&staged, keep_dirs)?;
        if dest.is_dir() {
            carry(dest, &staged, clean_dirs, keep_dirs, &exe)?;
        }
        let _ = std::fs::remove_file(staged.join(STAGING));
        swap_in(&staged, dest, keep_old)?;
        Ok(exe)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staged);
    }
    result
}

/// Goes back to the version kept by the last update, without downloading. Newer saves and config
/// the user edited come along; the newer version becomes the one kept.
pub fn rollback_dir(dest: &Path, clean_dirs: &[String], keep_dirs: &[String], exe: &str) -> Result<(), String> {
    let old = sibling(dest, "old");
    if !old.is_dir() {
        return Err(tr!("A versão anterior não está mais no PC."));
    }
    carry(dest, &old, clean_dirs, keep_dirs, exe)?;
    let tmp = sibling(dest, "swap");
    remove_dir(&tmp)?;
    rename(dest, &tmp).map_err(|e| swap_message(&e))?;
    if let Err(e) = rename(&old, dest) {
        let _ = rename(&tmp, dest);
        return Err(swap_message(&e));
    }
    // A volta já aconteceu: um erro aqui deixaria o registro na versão nova. Sem `.old`, o "voltar" some.
    let _ = rename(&tmp, &old);
    Ok(())
}

pub fn rollback_exe(dest_dir: &Path, name: &str) -> Result<(), String> {
    let target = dest_dir.join(name);
    let bak = sibling(&target, "bak");
    if !bak.is_file() {
        return Err(tr!("A versão anterior não está mais no PC."));
    }
    let tmp = sibling(&target, "swap");
    rename(&target, &tmp).map_err(|e| swap_message(&e))?;
    if let Err(e) = rename(&bak, &target) {
        let _ = rename(&tmp, &target);
        return Err(swap_message(&e));
    }
    // Mesmo caso do rollback_dir: o exe antigo já está no lugar.
    let _ = rename(&tmp, &bak);
    Ok(())
}

pub fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

/// The only folder an uninstall may delete: `<game>\<subdir>`, a real folder (never a link or a
/// junction) right inside the game folder, holding the recorded exe, and never one of `ours` (the
/// launcher's own folders) or a folder that holds one of them.
pub fn uninstall_target(game_dir: &Path, subdir: &str, exe: &str, ours: &[PathBuf]) -> Result<PathBuf, String> {
    use std::path::Component;
    let mut parts = Path::new(subdir).components();
    let (Some(Component::Normal(name)), None) = (parts.next(), parts.next()) else {
        return Err(tr!("A pasta deste port na nossa lista não é uma pasta simples. Por segurança, nada foi apagado."));
    };
    if !matches!(Path::new(exe).components().next(), Some(Component::Normal(first)) if first.eq_ignore_ascii_case(name)) {
        return Err(tr!("A instalação registrada não fica na pasta deste port. Por segurança, nada foi apagado."));
    }
    let game = std::fs::canonicalize(game_dir).map_err(|e| io_message(&e))?;
    let target = game_dir.join(name);
    let meta = std::fs::symlink_metadata(&target).map_err(|_| tr!("A pasta do port não está mais na pasta do jogo."))?;
    if is_link(&meta) || !meta.is_dir() {
        return Err(tr!("A pasta do port é um atalho para outro lugar. Por segurança, nada foi apagado."));
    }
    let real = std::fs::canonicalize(&target).map_err(|e| io_message(&e))?;
    if real == game || real.parent() != Some(game.as_path()) {
        return Err(tr!("A pasta do port não fica dentro da pasta do jogo. Por segurança, nada foi apagado."));
    }
    for own in ours {
        let own = std::fs::canonicalize(own).unwrap_or_else(|_| own.clone());
        if own.starts_with(&real) || real.starts_with(&own) {
            return Err(tr!("A pasta do port é uma pasta do launcher. Por segurança, nada foi apagado."));
        }
    }
    Ok(real)
}

/// Deletes the port folder and the copies the launcher keeps beside it (`.old`, `.new` and the
/// in-between names of a swap). The folder is first renamed aside, so a file held by a program
/// stops it before anything is deleted.
pub fn remove_port(dir: &Path) -> Result<(), String> {
    for leftover in BESIDE.iter().map(|s| sibling(dir, s)) {
        // A link with one of our names is not ours: left as it is.
        if std::fs::symlink_metadata(&leftover).is_ok_and(|m| !is_link(&m)) {
            remove_dir(&leftover)?;
        }
    }
    discard(dir, &sibling(dir, "trash"))
}

pub fn has_previous(dest_dir: &Path, exe_only: Option<&str>) -> bool {
    match exe_only {
        Some(name) => sibling(&dest_dir.join(name), "bak").is_file(),
        None => sibling(dest_dir, "old").is_dir(),
    }
}

/// `keep_old: false` is a repair of the same version: the broken file is replaced, the `.bak` stays.
pub fn place_exe(src: &Path, dest_dir: &Path, name: &str, keep_old: bool) -> Result<String, String> {
    std::fs::create_dir_all(dest_dir).map_err(|e| io_message(&e))?;
    let target = dest_dir.join(name);
    let bak = PathBuf::from(format!("{}.bak", target.display()));
    let moved = target.is_file() && keep_old;
    if moved {
        // The old `.bak` goes only after the new exe is in place.
        let prev = PathBuf::from(format!("{}.bak-prev", target.display()));
        let _ = std::fs::remove_file(&prev);
        let _ = std::fs::rename(&bak, &prev);
        rename(&target, &bak).map_err(|e| io_message(&e))?;
    }
    if let Err(e) = std::fs::copy(src, &target) {
        // A copy that failed (full disk) never leaves the port without its exe.
        if moved {
            let _ = std::fs::remove_file(&target);
            let _ = std::fs::rename(&bak, &target);
            let _ = std::fs::rename(PathBuf::from(format!("{}.bak-prev", target.display())), &bak);
        }
        return Err(io_message(&e));
    }
    let _ = std::fs::remove_file(PathBuf::from(format!("{}.bak-prev", target.display())));
    Ok(name.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    fn make_zip(path: &Path, files: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, body) in files {
            w.start_file(*name, SimpleFileOptions::default()).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn hash_and_size_verification() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.zip");
        std::fs::write(&f, b"abc").unwrap();
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256_file(&f).unwrap(), sha);
        assert!(verify(&f, Some(3), Some(&sha.to_uppercase())).is_ok());
        assert!(verify(&f, None, None).is_ok());
        assert_eq!(verify(&f, Some(3), Some(&"0".repeat(64))).unwrap_err(), "O arquivo baixado não confere com o SHA-256 publicado.");
        assert!(!f.exists(), "a file that fails verification is deleted");
        std::fs::write(&f, b"abc").unwrap();
        assert_eq!(verify(&f, Some(4), None).unwrap_err(), "Download incompleto. Tente de novo.");
    }

    #[test]
    fn extract_picks_exe_and_cleans_shaders() {
        let dir = tempfile::tempdir().unwrap();
        let z = dir.path().join("p.zip");
        make_zip(&z, &[("Launcher.exe", b"MZ"), ("bin/port.exe", b"MZ"), ("shaders/new.bin", b"1")]);
        let dest = dir.path().join("game").join("port");
        std::fs::create_dir_all(dest.join("shaders")).unwrap();
        std::fs::write(dest.join("shaders").join("old.bin"), b"0").unwrap();
        let exe = extract(&z, &dest, &["bin\\port.exe".into()], &["shaders".into()]).unwrap();
        assert_eq!(exe, "bin/port.exe");
        assert!(dest.join("bin/port.exe").is_file() && dest.join("shaders/new.bin").is_file());
        assert!(!dest.join("shaders/old.bin").exists());
        assert_eq!(extract(&z, &dest, &[], &[]).unwrap(), "Launcher.exe");
        assert!(extract(&z, &dest, &["missing.exe".into()], &[]).unwrap_err().contains("missing.exe"));
    }

    #[test]
    fn extract_refuses_path_traversal_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let z = dir.path().join("evil.zip");
        make_zip(&z, &[("ok.exe", b"MZ"), ("../escape.txt", b"x")]);
        let dest = dir.path().join("dest");
        assert!(extract(&z, &dest, &[], &[]).is_err());
        assert!(!dir.path().join("escape.txt").exists());
        assert!(!dest.join("ok.exe").exists());
    }

    fn read(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn update_swaps_folders_and_keeps_user_files() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("vodka");
        let keep = ["mods".to_string()];
        let v1 = dir.path().join("v1.zip");
        make_zip(&v1, &[("vodka.exe", b"v1"), ("settings.ini", b"default1"), ("old.dll", b"x"), ("shaders/a.bin", b"1"), ("data/map.bin", b"m1")]);
        install_zip(&v1, &dest, &["vodka.exe".into()], &["shaders".into()], &keep, true).unwrap();
        assert!(dest.join(RECORD).is_file() && !has_previous(&dest, None));
        std::fs::write(dest.join("settings.ini"), b"mine").unwrap();
        std::fs::create_dir_all(dest.join("mods")).unwrap();
        std::fs::write(dest.join("mods/trainer.asi"), b"mod").unwrap();
        std::fs::write(dest.join("D3D12Core.dll"), b"runtime").unwrap();
        std::fs::create_dir_all(dest.join("saves")).unwrap();
        std::fs::write(dest.join("saves/slot1.bin"), b"save").unwrap();
        std::fs::write(dest.join("shaders/cache.bin"), b"c").unwrap();

        let v2 = dir.path().join("v2.zip");
        make_zip(&v2, &[("vodka.exe", b"v2"), ("settings.ini", b"default2"), ("shaders/b.bin", b"2"), ("data/map.bin", b"m2")]);
        install_zip(&v2, &dest, &["vodka.exe".into()], &["shaders".into()], &keep, true).unwrap();
        assert_eq!(read(&dest.join("vodka.exe")), "v2");
        assert_eq!(read(&dest.join("settings.ini")), "mine", "edited config is never overwritten");
        assert_eq!(read(&dest.join("data/map.bin")), "m2", "untouched author data takes the new version");
        assert_eq!(read(&dest.join("mods/trainer.asi")), "mod");
        assert_eq!(read(&dest.join("D3D12Core.dll")), "runtime");
        assert_eq!(read(&dest.join("saves/slot1.bin")), "save");
        assert!(!dest.join("old.dll").exists(), "files the author dropped go away");
        assert!(!dest.join("shaders/cache.bin").exists() && !dest.join("shaders/a.bin").exists());
        assert!(has_previous(&dest, None));
        assert_eq!(read(&dir.path().join("vodka.old/vodka.exe")), "v1");
        assert!(!dir.path().join("vodka.new").exists());

        std::fs::write(dest.join("saves/slot1.bin"), b"newer save").unwrap();
        rollback_dir(&dest, &["shaders".into()], &keep, "vodka.exe").unwrap();
        assert_eq!(read(&dest.join("vodka.exe")), "v1");
        assert_eq!(read(&dest.join("saves/slot1.bin")), "newer save", "saves made after the update survive going back");
        assert_eq!(read(&dest.join("settings.ini")), "mine");
        assert_eq!(read(&dir.path().join("vodka.old/vodka.exe")), "v2", "going back keeps the newer version to return to");
    }

    #[test]
    fn repair_replaces_changed_exe_and_keeps_old_version() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("p");
        let z = dir.path().join("p.zip");
        make_zip(&z, &[("p.exe", b"good")]);
        install_zip(&z, &dest, &[], &[], &[], true).unwrap();
        install_zip(&z, &dest, &[], &[], &[], true).unwrap();
        std::fs::write(dir.path().join("p.old/marker"), b"kept").unwrap();
        std::fs::write(dest.join("p.exe"), b"").unwrap();
        install_zip(&z, &dest, &[], &[], &[], false).unwrap();
        assert_eq!(read(&dest.join("p.exe")), "good");
        assert!(dir.path().join("p.old/marker").is_file(), "a repair does not replace the version kept for going back");
        assert!(!dir.path().join("p.trash").exists());
    }

    #[test]
    fn failed_update_leaves_previous_install_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("p");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("p.exe"), b"v1").unwrap();
        let z = dir.path().join("bad.zip");
        make_zip(&z, &[("other.exe", b"x")]);
        assert!(install_zip(&z, &dest, &["p.exe".into()], &[], &[], true).is_err());
        assert_eq!(read(&dest.join("p.exe")), "v1");
        assert!(!dir.path().join("p.new").exists() && !dir.path().join("p.old").exists());
        // The port is open: Windows refuses to rename its folder, and nothing changes.
        let z = dir.path().join("good.zip");
        make_zip(&z, &[("p.exe", b"v2")]);
        let open = std::fs::File::open(dest.join("p.exe")).unwrap();
        let locked = install_zip(&z, &dest, &["p.exe".into()], &[], &[], true);
        drop(open);
        if locked.is_err() {
            assert_eq!(read(&dest.join("p.exe")), "v1");
            assert!(!dir.path().join("p.new").exists());
        }
    }

    #[test]
    fn a_swap_cut_by_a_power_loss_is_undone_at_the_next_start() {
        let put = |root: &Path, names: &[&str]| {
            for n in names {
                std::fs::create_dir_all(root.join(n)).unwrap();
                std::fs::write(root.join(n).join("who"), n).unwrap();
            }
        };
        // What is beside the missing port folder, and which one must come back.
        for (left, back) in [
            (&["p.new", "p.old", "p.old-prev"][..], Some("p.old")),
            (&["p.swap", "p.old"][..], Some("p.swap")),
            (&["p.new", "p.trash"][..], Some("p.trash")),
            (&["p.old"][..], None),
            (&["p.trash"][..], None),
            (&["p.new"][..], None),
        ] {
            let dir = tempfile::tempdir().unwrap();
            put(dir.path(), left);
            recover(&dir.path().join("p"));
            assert_eq!(std::fs::read_to_string(dir.path().join("p/who")).ok().as_deref(), back, "{left:?}");
            if left.contains(&"p.old-prev") {
                assert_eq!(std::fs::read_to_string(dir.path().join("p.old/who")).unwrap(), "p.old-prev");
            }
        }
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), &["p", "p.old", "p.new"]);
        recover(&dir.path().join("p"));
        assert_eq!(std::fs::read_to_string(dir.path().join("p/who")).unwrap(), "p", "a port in place is never replaced");
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), &["p.old", "p.new"]);
        std::fs::write(dir.path().join("p.new").join(STAGING), b"").unwrap();
        recover(&dir.path().join("p"));
        assert!(!dir.path().join("p").exists(), "an unfinished install is no proof of a swap");
    }

    #[test]
    fn going_back_keeps_a_mod_off_or_on_as_it_is_now() {
        let dir = tempfile::tempdir().unwrap();
        let (now, old) = (dir.path().join("p"), dir.path().join("p.old"));
        for (root, files) in [(&now, ["mods/a.asi.off", "mods/b.asi"]), (&old, ["mods/a.asi", "mods/b.asi.off"])] {
            std::fs::create_dir_all(root.join("mods")).unwrap();
            for f in files {
                std::fs::write(root.join(f), b"m").unwrap();
            }
        }
        rollback_dir(&now, &[], &[], "p.exe").unwrap();
        let mut left: Vec<String> = std::fs::read_dir(now.join("mods")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["a.asi.off", "b.asi"]);
        assert_eq!(carried_size(&now), 2);
    }

    #[test]
    fn update_and_rollback_keep_the_6m_put_in_the_port() {
        let dir = tempfile::tempdir().unwrap();
        let (zip, dest) = (dir.path().join("p.zip"), dir.path().join("port"));
        let exe = ["larp.exe".to_string()];
        let install = |body: &[u8]| {
            make_zip(&zip, &[("bin/larp.exe", body)]);
            install_zip(&zip, &dest, &exe, &[], &[], true).unwrap();
        };
        install(b"v1");
        let files = ["bin/mods/sixm.dll", "bin/mods/sixm_host.dll", "bin/mods/.sixm-launcher-state.json", "bin/mods/.imagic-6m.json"];
        std::fs::create_dir_all(dest.join("bin/mods")).unwrap();
        for f in files {
            std::fs::write(dest.join(f), "old").unwrap();
        }
        install(b"v2");
        for f in files {
            std::fs::write(dest.join(f), "new").unwrap();
        }
        // The kept version has its own older copy: going back brings the newer one.
        rollback_dir(&dest, &[], &[], "bin/larp.exe").unwrap();
        for f in files {
            assert_eq!(read(&dest.join(f)), "new", "{f}");
        }
    }

    #[test]
    fn rollback_exe_swaps_backup() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("new.exe");
        std::fs::write(&src, b"new").unwrap();
        let dest = dir.path().join("darner");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("darner.exe"), b"old").unwrap();
        place_exe(&src, &dest, "darner.exe", true).unwrap();
        assert!(has_previous(&dest, Some("darner.exe")));
        rollback_exe(&dest, "darner.exe").unwrap();
        assert_eq!(read(&dest.join("darner.exe")), "old");
        assert_eq!(read(&dest.join("darner.exe.bak")), "new");
        assert!(rollback_dir(&dest, &[], &[], "").is_err());
    }

    #[test]
    fn place_exe_keeps_backup() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("Darner-1.2.exe");
        std::fs::write(&src, b"new").unwrap();
        let dest = dir.path().join("darner");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("darner.exe"), b"old").unwrap();
        place_exe(&src, &dest, "darner.exe", true).unwrap();
        assert_eq!(std::fs::read(dest.join("darner.exe")).unwrap(), b"new");
        assert_eq!(std::fs::read(dest.join("darner.exe.bak")).unwrap(), b"old");
    }

    #[test]
    fn exact_exe_path_wins_and_a_versioned_top_folder_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let names = |e: &[&str]| e.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let yot = dir.path().join("yotikz.zip");
        make_zip(&yot, &[("bin/yotikz.exe", b"engine"), ("Yotikz.exe", b"launcher")]);
        assert_eq!(extract(&yot, &dir.path().join("y"), &names(&["Yotikz.exe"]), &[]).unwrap(), "Yotikz.exe");
        let palm = dir.path().join("palm.zip");
        make_zip(&palm, &[("Palmline-2026.12.22/palmline.exe", b"p"), ("Palmline-2026.12.22/D3D12/D3D12Core.dll", b"d"), ("Palmline-2026.12.22/controls.ini", b"c")]);
        let dest = dir.path().join("palmline");
        assert_eq!(extract(&palm, &dest, &names(&["palmline.exe"]), &[]).unwrap(), "palmline.exe");
        assert!(dest.join("D3D12").join("D3D12Core.dll").is_file() && dest.join("controls.ini").is_file());
        let kel = dir.path().join("kel.zip");
        make_zip(&kel, &[("Kelvaroq/Kelvaroq.exe", b"k"), ("Kelvaroq/kelvaroq-cli.exe", b"c")]);
        assert_eq!(extract(&kel, &dir.path().join("k"), &names(&["Kelvaroq.exe"]), &[]).unwrap(), "Kelvaroq.exe");
        let clancy = dir.path().join("clancy.zip");
        make_zip(&clancy, &[("bin/clancy.exe", b"x"), ("bin/SDL3.dll", b"s")]);
        assert_eq!(extract(&clancy, &dir.path().join("c"), &names(&["bin/clancy.exe"]), &[]).unwrap(), "bin/clancy.exe", "a top folder the manifest names stays");
        let mixed = dir.path().join("mixed.zip");
        let spaced = dir.path().join("spaced.zip");
        make_zip(&spaced, &[("Port-1.0/Port Launcher.exe", b"l"), ("Port-1.0/bin/Port.exe", b"p")]);
        assert_eq!(extract(&spaced, &dir.path().join("s"), &names(&["Port Launcher.exe"]), &[]).unwrap(), "Port Launcher.exe");
        make_zip(&mixed, &[("a/x.exe", b"x"), ("readme.txt", b"r")]);
        assert_eq!(extract(&mixed, &dir.path().join("m"), &names(&["x.exe"]), &[]).unwrap(), "a/x.exe");
    }

    #[test]
    fn failed_swap_or_copy_keeps_the_previous_version() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("port");
        std::fs::create_dir_all(dir.path().join("port.old")).unwrap();
        std::fs::write(dir.path().join("port.old").join("v1.txt"), b"1").unwrap();
        std::fs::create_dir_all(&dest).unwrap();
        assert!(swap_in(&dir.path().join("missing.new"), &dest, true).is_err());
        assert!(dir.path().join("port.old").join("v1.txt").is_file(), "the kept version survives a failed swap");
        assert!(dest.is_dir());
        let exe_dir = dir.path().join("e");
        std::fs::create_dir_all(&exe_dir).unwrap();
        std::fs::write(exe_dir.join("p.exe"), b"old").unwrap();
        assert!(place_exe(&dir.path().join("no-such-download"), &exe_dir, "p.exe", true).is_err());
        assert_eq!(std::fs::read(exe_dir.join("p.exe")).unwrap(), b"old", "never left without an exe");
        assert!(source_changed("Erro ao baixar: HTTP 404.") && !source_changed("Erro ao baixar: sem conexão."));
    }

    #[tokio::test]
    async fn download_resumes_partial_file() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("f.zip");
        std::fs::write(dir.path().join("f.zip.part"), b"hello ").unwrap();
        std::fs::write(dir.path().join("f.zip.part.v"), b"\"v1\"").unwrap();
        let resumed = server
            .mock("GET", "/f.zip")
            .match_header("range", "bytes=6-")
            .match_header("if-range", "\"v1\"")
            .with_status(206)
            .with_body("world")
            .create_async()
            .await;
        let mut seen = 0;
        download(&download_client(), &format!("{}/f.zip", server.url()), &dest, Some(11), |d, _| seen = d).await.unwrap();
        resumed.assert_async().await;
        assert_eq!(std::fs::read(&dest).unwrap(), b"hello world");
        assert_eq!(seen, 11);
        assert!(!dir.path().join("f.zip.part.v").exists());
        // A `.part` from another file (no validator, or the file changed: 200) is never appended to.
        let other = dir.path().join("g.zip");
        std::fs::write(dir.path().join("g.zip.part"), b"stale").unwrap();
        let full = server.mock("GET", "/g.zip").match_header("range", mockito::Matcher::Missing).with_header("etag", "\"v2\"").with_body("fresh").create_async().await;
        download(&download_client(), &format!("{}/g.zip", server.url()), &other, None, |_, _| {}).await.unwrap();
        full.assert_async().await;
        assert_eq!(std::fs::read(&other).unwrap(), b"fresh");
    }

    #[tokio::test]
    async fn download_retries_expired_link_and_reports_http_errors() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let expired = server.mock("GET", "/f.zip").with_status(403).expect(1).create_async().await;
        let url = format!("{}/f.zip", server.url());
        let client = download_client();
        let target = dir.path().join("f.zip");
        let task = download(&client, &url, &target, None, |_, _| {});
        let ok = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            expired.remove_async().await;
            server.mock("GET", "/f.zip").with_body("data").create_async().await
        };
        let (result, _ok) = tokio::join!(task, ok);
        result.unwrap();
        assert_eq!(std::fs::read(dir.path().join("f.zip")).unwrap(), b"data");

        let mut server = mockito::Server::new_async().await;
        server.mock("GET", "/g.zip").with_status(404).create_async().await;
        let err = download(&client, &format!("{}/g.zip", server.url()), &dir.path().join("g.zip"), None, |_, _| {}).await;
        assert_eq!(err.unwrap_err(), "Erro ao baixar: HTTP 404.");
    }

    #[test]
    fn update_from_a_top_folder_install_brings_config_and_saves_to_the_new_layout() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("palmline");
        let keep = ["data/7952987A".to_string()];
        // As the launcher before the fix installed it: everything inside the zip's top folder.
        let top = dest.join("Palmline-2026.12.20");
        std::fs::create_dir_all(top.join("data").join("7952987A")).unwrap();
        std::fs::write(top.join("palmline.exe"), b"v1").unwrap();
        std::fs::write(top.join("controls.example.ini"), b"default").unwrap();
        std::fs::write(dest.join(RECORD), "palmline-2026.12.20/palmline.exe\npalmline-2026.12.20/controls.example.ini\t3c0b6dbe").unwrap();
        std::fs::write(top.join("controls.ini"), b"mine").unwrap();
        std::fs::write(top.join("data").join("7952987A").join("slot1.sav"), b"save").unwrap();
        let v2 = dir.path().join("v2.zip");
        make_zip(&v2, &[("Palmline-2026.12.22/palmline.exe", b"v2"), ("Palmline-2026.12.22/controls.example.ini", b"default2")]);
        install_zip(&v2, &dest, &["palmline.exe".into()], &[], &keep, true).unwrap();
        assert_eq!(read(&dest.join("palmline.exe")), "v2");
        assert_eq!(read(&dest.join("controls.ini")), "mine", "the user's config is where the port now reads it");
        assert_eq!(read(&dest.join("data").join("7952987A").join("slot1.sav")), "save", "portable saves too");
        assert!(!dest.join("Palmline-2026.12.20").exists(), "the old top folder is not dragged along");
    }

    #[test]
    fn going_back_to_a_top_folder_version_takes_the_newer_saves_into_it() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("palmline");
        let old = dir.path().join("palmline.old").join("Palmline-2026.12.20");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("palmline.exe"), b"v1").unwrap();
        std::fs::create_dir_all(dest.join("data")).unwrap();
        std::fs::write(dest.join("palmline.exe"), b"v2").unwrap();
        std::fs::write(dest.join("data").join("slot1.sav"), b"newer").unwrap();
        rollback_dir(&dest, &[], &[], "palmline.exe").unwrap();
        assert_eq!(read(&dest.join("Palmline-2026.12.20").join("palmline.exe")), "v1");
        assert_eq!(read(&dest.join("Palmline-2026.12.20").join("data").join("slot1.sav")), "newer");
    }

    /// A zip whose central directory declares `declared` bytes for each entry (a zip bomb's shape).
    fn bomb(path: &Path, entries: usize, declared: u32) {
        let files: Vec<(String, Vec<u8>)> = (0..entries).map(|i| (format!("f{i}.bin"), vec![0u8; 16])).collect();
        let refs: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        make_zip(path, &refs);
        let mut bytes = std::fs::read(path).unwrap();
        let mut i = 0;
        while i + 28 <= bytes.len() {
            if bytes[i..i + 4] == [0x50, 0x4b, 0x01, 0x02] {
                bytes[i + 24..i + 28].copy_from_slice(&declared.to_le_bytes());
                i += 46;
            } else {
                i += 1;
            }
        }
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn a_zip_bomb_is_refused_before_anything_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let z = dir.path().join("bomb.zip");
        bomb(&z, 2, 0xF000_0000);
        let dest = dir.path().join("p");
        let err = extract(&z, &dest, &[], &[]).unwrap_err();
        assert!(err.contains("tamanho fora do normal"), "{err}");
        assert!(!dest.exists() || std::fs::read_dir(&dest).unwrap().next().is_none(), "nothing written");
        assert!(install_zip(&z, &dest, &[], &[], &[], true).is_err());
        assert!(!dir.path().join("p.new").exists());
    }

    #[test]
    fn a_corrupted_package_is_refused_and_its_download_goes() {
        let dir = tempfile::tempdir().unwrap();
        let z = dir.path().join("p.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
        w.start_file("p.exe", SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
        w.write_all(b"MZ-conteudo-do-port").unwrap();
        w.finish().unwrap();
        let mut bytes = std::fs::read(&z).unwrap();
        let at = bytes.windows(8).position(|b| b == b"conteudo").unwrap();
        bytes[at] = b'X';
        std::fs::write(&z, bytes).unwrap();
        let err = install_zip(&z, &dir.path().join("p"), &[], &[], &[], true).unwrap_err();
        assert!(err.contains("corrompido"), "{err}");
        assert!(bad_download(&err), "the bad file is deleted so the retry downloads it again");
        assert!(!dir.path().join("p").exists() && !dir.path().join("p.new").exists());
    }

    #[tokio::test]
    async fn a_download_stops_past_the_published_size() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        server.mock("GET", "/big.zip").with_body(vec![0u8; 3 << 20]).create_async().await;
        let dest = dir.path().join("big.zip");
        let err = download(&download_client(), &format!("{}/big.zip", server.url()), &dest, Some(1000), |_, _| {}).await;
        assert!(err.is_err(), "3 MB where the release says 1000 bytes");
        assert!(!dest.exists() && !dir.path().join("big.zip.part").exists());
    }

    #[test]
    fn a_swapped_library_of_the_port_is_noticed_and_an_old_list_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("vodka");
        let z = dir.path().join("v.zip");
        make_zip(&z, &[("vodka.exe", b"MZ"), ("sl.interposer.dll", b"good"), ("readme.md", b"r")]);
        install_zip(&z, &dest, &["vodka.exe".into()], &[], &[], true).unwrap();
        assert!(changed_binaries(&dest).is_empty());
        std::fs::write(dest.join("sl.interposer.dll"), b"evil").unwrap();
        std::fs::write(dest.join("readme.md"), b"edited").unwrap();
        assert_eq!(changed_binaries(&dest), ["sl.interposer.dll"]);
        std::fs::remove_file(dest.join("sl.interposer.dll")).unwrap();
        assert!(changed_binaries(&dest).is_empty(), "a missing file is no threat");
        std::fs::write(dest.join(RECORD), "vodka.exe\nsl.interposer.dll").unwrap();
        assert!(changed_binaries(&dest).is_empty(), "installs from before the hashes are not checked");
    }

    #[test]
    fn failures_are_told_apart_in_every_language() {
        for l in i18n::Lang::ALL {
            let say = |key: &str| i18n::text_in(l, key).replace("{code}", "404").replace("{rel}", "a.dll").replace("{count}", "9").replace("{name}", "p.zip").replace("{exe}", "p.exe");
            for key in [NOT_A_ZIP, COMPRESSION, LEAVES_FOLDER, UNPACKS_HUGE, CORRUPT, TOO_MANY, MISSING_EXE, NO_EXE, PAST_SIZE, DISK_FULL] {
                assert!(bad_download(&say(key)), "{l:?} {key}");
            }
            for key in [HTTP_ERROR, SHA_MISMATCH, INCOMPLETE, INCOMPLETE_KEPT] {
                assert!(source_changed(&say(key)) && !bad_download(&say(key)), "{l:?} {key}");
            }
            assert!(!source_changed(&i18n::text_in(l, HTTP_ERROR).replace("{code}", "500")), "{l:?}");
            assert!(!source_changed(&i18n::text_in(l, "Erro ao baixar: sem conexão.")), "{l:?}");
        }
    }

    #[test]
    fn only_a_bad_package_or_a_full_disk_deletes_the_download() {
        let held = swap_message(&std::io::Error::from_raw_os_error(5));
        assert!(!bad_download(&held), "antivirus holding files: the retry reuses the download");
        assert!(!bad_download(&io_message(&std::io::Error::from_raw_os_error(32))));
        assert!(bad_download(&io_message(&std::io::Error::from_raw_os_error(112))));
        assert!(bad_download("O pacote baixado não é um .zip válido."));
        assert!(io_message(&std::io::Error::from_raw_os_error(3)).contains("Escolha a pasta de novo"), "never os error 3");
    }

    #[test]
    fn a_half_made_new_folder_is_cleaned_only_when_it_is_ours() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("kelvaroq");
        std::fs::create_dir_all(dir.path().join("kelvaroq.new")).unwrap();
        std::fs::write(dir.path().join("kelvaroq.new").join(STAGING), b"").unwrap();
        std::fs::write(dir.path().join("kelvaroq.new").join("big.pak"), b"x").unwrap();
        clean_staged(&dest);
        assert!(!dir.path().join("kelvaroq.new").exists());
        let other = dir.path().join("mods");
        std::fs::create_dir_all(dir.path().join("mods.new")).unwrap();
        clean_staged(&other);
        assert!(dir.path().join("mods.new").exists(), "a folder without our mark is never touched");
        let z = dir.path().join("k.zip");
        make_zip(&z, &[("Kelvaroq.exe", b"MZ")]);
        install_zip(&z, &dest, &[], &[], &[], true).unwrap();
        assert!(!dest.join(STAGING).exists() && !read(&dest.join(RECORD)).contains(STAGING));
    }

    #[test]
    fn uninstall_deletes_only_the_port_folder_inside_the_game() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("game");
        let port = game.join("vodka");
        std::fs::create_dir_all(port.join("data")).unwrap();
        std::fs::write(port.join("vodka.exe"), b"MZ").unwrap();
        let ours = [root.path().join("appdata")];
        let target = uninstall_target(&game, "vodka", "vodka\\vodka.exe", &ours).unwrap();
        assert_eq!(target, std::fs::canonicalize(&port).unwrap());

        let refused = |subdir: &str, exe: &str| uninstall_target(&game, subdir, exe, &ours).unwrap_err();
        assert!(refused("..", "..\\x.exe").contains("pasta simples"), "escape by ..");
        assert!(refused("vodka\\..\\..", "vodka\\x.exe").contains("pasta simples"));
        assert!(refused("", "vodka.exe").contains("pasta simples"), "the game folder itself");
        assert!(refused("C:\\", "C:\\x.exe").contains("pasta simples"), "a drive root");
        assert!(refused("vodka", "larp\\larp.exe").contains("não fica na pasta"), "record of another folder");
        assert!(refused("vodka", "vodka.exe").contains("não fica na pasta"), "exe at the game root");
        assert!(refused("missing", "missing\\m.exe").contains("não está mais"), "missing folder");
        std::fs::write(game.join("file"), b"").unwrap();
        assert!(refused("file", "file\\x.exe").contains("atalho"), "a file is not a port folder");
        let inside = [port.join("data")];
        assert!(uninstall_target(&game, "vodka", "vodka\\vodka.exe", &inside).unwrap_err().contains("pasta do launcher"));
        assert!(uninstall_target(&game, "vodka", "vodka\\vodka.exe", std::slice::from_ref(&game)).unwrap_err().contains("pasta do launcher"));
        assert!(port.join("vodka.exe").is_file(), "nothing deleted by the checks");
    }

    #[cfg(windows)]
    #[test]
    fn uninstall_never_follows_a_junction_out_of_the_game_folder() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("game");
        let outside = root.path().join("precious");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keep.txt"), b"x").unwrap();
        let link = game.join("vodka");
        let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&link).arg(&outside).output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stdout));
        let err = uninstall_target(&game, "vodka", "vodka\\vodka.exe", &[]).unwrap_err();
        assert!(err.contains("atalho"), "{err}");
        assert!(outside.join("keep.txt").is_file());
    }

    #[test]
    fn remove_port_takes_the_kept_versions_and_nothing_else() {
        let game = tempfile::tempdir().unwrap();
        let g = game.path();
        for d in ["p", "p.old", "p.new", "p.trash", "p2", "other"] {
            std::fs::create_dir_all(g.join(d).join("sub")).unwrap();
            std::fs::write(g.join(d).join("sub").join("f"), b"x").unwrap();
        }
        std::fs::write(g.join("game_scarlett_master.exe"), b"MZ").unwrap();
        remove_port(&g.join("p")).unwrap();
        for gone in ["p", "p.old", "p.new", "p.trash"] {
            assert!(!g.join(gone).exists(), "{gone}");
        }
        for kept in ["p2/sub/f", "other/sub/f", "game_scarlett_master.exe"] {
            assert!(g.join(kept).is_file(), "{kept}");
        }
    }
}
