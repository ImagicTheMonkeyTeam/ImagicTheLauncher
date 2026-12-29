use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::install;
use crate::manifest::{safe_relative, Port};
use crate::portwatch::Vendor;

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeDef {
    pub label: String,
    #[serde(default)]
    pub nvidia_only: bool,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub archive: Option<Pinned>,
    pub files: Vec<RuntimeFile>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Pinned {
    pub url: String,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct RuntimeFile {
    pub name: String,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
}

/// A Microsoft package installed by winget; `check` is the file that shows it is already there.
#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Winget {
    pub id: String,
    pub label: String,
    pub check: String,
}

// Runtimes come only from the makers' own repos and packages; anything else in the manifest is rejected.
const GITHUB_REPOS: &[(&str, &str)] = &[
    ("NVIDIA/DLSS", "NVIDIA"),
    ("NVIDIA-RTX/Streamline", "NVIDIA"),
    ("GPUOpen-LibrariesAndSDKs/FidelityFX-SDK", "AMD"),
    ("libsdl-org/SDL", "SDL"),
];
// Anyone can publish on nuget.org: only Microsoft's own package ids, and only with a pinned SHA-256.
const NUGET_IDS: &[&str] = &["microsoft.direct3d.d3d12"];
const NUGET: &str = "https://api.nuget.org/";

/// The maker behind a runtime URL, checked on the parsed URL: no percent-escapes, no `..`, no other
/// port or user, and the exact repo or package id (`github.com/microsoft/%2e%2e/attacker` is refused).
fn maker(raw: &str) -> Option<&'static str> {
    if raw.len() >= 500 || raw.contains(|c: char| c.is_whitespace() || c.is_control() || c == '%' || c == '\\') {
        return None;
    }
    let url = reqwest::Url::parse(raw).ok()?;
    let plain = url.as_str() == raw && url.scheme() == "https" && url.username().is_empty() && url.password().is_none() && url.port().is_none() && url.query().is_none() && url.fragment().is_none();
    plain.then_some(())?;
    let seg: Vec<&str> = url.path_segments()?.collect();
    match (url.host_str()?, seg.as_slice()) {
        ("api.nuget.org", ["v3-flatcontainer", id, version, file]) if NUGET_IDS.contains(id) && *file == format!("{id}.{version}.nupkg") => Some("Microsoft"),
        ("github.com", [owner, repo, _, _, ..]) => GITHUB_REPOS.iter().find(|(r, _)| r.eq_ignore_ascii_case(&format!("{owner}/{repo}"))).map(|(_, m)| *m),
        _ => None,
    }
}

fn official(url: &str) -> bool {
    maker(url).is_some()
}

/// Catalog keys are the runtime kind, optionally with a version: `agility` or `agility@1.621.0`.
pub fn kind(name: &str) -> &str {
    name.split('@').next().unwrap_or(name)
}

const CHECK_ROOTS: &[(&str, &str)] = &[("{windows}", "SystemRoot"), ("{programFiles}", "ProgramFiles"), ("{programFilesX86}", "ProgramFiles(x86)")];

impl Winget {
    pub fn valid(&self) -> bool {
        let id_ok = self.id.len() < 100
            && self.id.strip_prefix("Microsoft.").is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_alphanumeric() || ".+-_".contains(c)));
        id_ok && !self.label.is_empty() && self.check_path_with(|_| Some("C:\\x".into())).is_some()
    }

    fn check_path_with(&self, env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
        let (root, rest) = self.check.split_once(['\\', '/'])?;
        let var = CHECK_ROOTS.iter().find(|(r, _)| *r == root)?.1;
        (!rest.is_empty() && safe_relative(rest)).then_some(())?;
        Some(PathBuf::from(env(var)?).join(rest.replace('/', "\\")))
    }

    pub fn present(&self) -> bool {
        self.check_path_with(|v| std::env::var(v).ok()).is_some_and(|p| p.exists())
    }
}

fn hex64(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

impl RuntimeDef {
    /// Every file written must be pinned: by its own SHA-256 or by the SHA-256 of the archive it comes from.
    pub fn valid(&self) -> bool {
        let archive_sha = self.archive.as_ref().and_then(|a| a.sha256.as_deref());
        let archive_ok = self.archive.as_ref().is_none_or(|a| official(&a.url) && (a.sha256.is_some() || !a.url.starts_with(NUGET))) && archive_sha.is_none_or(hex64);
        let files_ok = !self.files.is_empty()
            && self.files.iter().all(|f| {
                let source = match (&self.archive, &f.url) {
                    (Some(_), None) => true,
                    (None, Some(url)) => official(url),
                    _ => false,
                };
                let pinned = match f.sha256.as_deref() {
                    Some(sha) => hex64(sha),
                    None => archive_sha.is_some(),
                };
                source && pinned && !f.name.is_empty() && safe_relative(&f.name)
            });
        archive_ok && files_ok && safe_relative(&self.folder)
    }

    pub fn source(&self) -> Option<&'static str> {
        self.archive.as_ref().and_then(|a| maker(&a.url)).or_else(|| self.files.iter().find_map(|f| f.url.as_deref().and_then(maker)))
    }

    fn target(&self, dir: &Path, file: &RuntimeFile) -> PathBuf {
        dir.join(&self.folder).join(file.name.replace('/', "\\"))
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub name: String,
    pub label: Option<String>,
    pub present: Option<bool>,
    pub auto: bool,
    pub applies: bool,
    pub source: Option<String>,
    pub winget: bool,
}

const KNOWN_FILES: &[(&str, &[&str])] = &[
    ("agility", &["d3d12core.dll"]),
    ("dlss", &["nvngx_dlss.dll"]),
    ("streamline", &["sl.interposer.dll"]),
    ("fsr", &["amd_fidelityfx_dx12.dll", "amd_fidelityfx_loader_dx12.dll"]),
    ("sdl3", &["sdl3.dll"]),
];

fn files_below(dir: &Path, depth: u32, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() && depth > 0 {
            files_below(&p, depth - 1, out);
        } else if p.is_file() {
            out.push(e.file_name().to_string_lossy().to_lowercase());
        }
    }
}

/// The runtimes of a port this launcher can fetch by itself: the port must say where they go
/// (`runtimeDir`), the manifest must pin the source, and NVIDIA-only ones skip other cards.
pub fn wanted<'a>(port: &'a Port, catalog: &'a std::collections::BTreeMap<String, RuntimeDef>, vendor: Vendor) -> Vec<(&'a str, &'a RuntimeDef)> {
    if port.runtime_dir.is_none() {
        return vec![];
    }
    port.runtimes
        .iter()
        .filter_map(|name| catalog.get(name).map(|def| (name.as_str(), def)))
        .filter(|(_, def)| !def.nvidia_only || vendor == Vendor::Nvidia)
        .collect()
}

pub fn runtime_dir(port: &Port, game: &Path) -> Option<PathBuf> {
    port.runtime_dir.as_ref().map(|d| game.join(&port.subdir).join(d.replace('/', "\\")))
}

pub fn status(
    port: &Port,
    catalog: &std::collections::BTreeMap<String, RuntimeDef>,
    vendor: Vendor,
    game: Option<&Path>,
) -> Vec<Status> {
    let mut found = Vec::new();
    if let Some(g) = game {
        files_below(&g.join(&port.subdir), 3, &mut found);
    }
    let auto = wanted(port, catalog, vendor);
    let mut rows: Vec<Status> = port
        .runtimes
        .iter()
        .map(|name| {
            let def = catalog.get(name).filter(|_| port.runtime_dir.is_some());
            let mine = auto.iter().find(|(n, _)| n == name).map(|(_, d)| *d);
            let present = game.map(|g| match (mine, runtime_dir(port, g)) {
                (Some(def), Some(dir)) => def.files.iter().all(|f| def.target(&dir, f).is_file()),
                _ => KNOWN_FILES
                    .iter()
                    .find(|(n, _)| *n == kind(name))
                    .is_some_and(|(_, files)| files.iter().any(|f| found.contains(&f.to_string()))),
            });
            Status {
                name: name.clone(),
                label: def.map(|d| d.label.clone()),
                present,
                auto: mine.is_some(),
                applies: def.is_none_or(|d| !d.nvidia_only || vendor == Vendor::Nvidia),
                source: def.and_then(|d| d.source()).map(Into::into),
                winget: false,
            }
        })
        .collect();
    rows.extend(port.winget.iter().map(|w| Status {
        name: w.id.clone(),
        label: Some(w.label.clone()),
        present: Some(w.present()),
        auto: true,
        applies: true,
        source: Some("Microsoft".into()),
        winget: true,
    }));
    rows
}

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Reads the listed files out of the maker's archive and checks each one against its pinned
/// SHA-256 before anything is written.
pub fn pick_files(archive: &Path, def: &RuntimeDef) -> Result<Vec<(RuntimeFile, Vec<u8>)>, String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| tr!("O pacote do fabricante não é um .zip válido."))?;
    let mut out = Vec::new();
    for wanted in &def.files {
        let path = wanted.from.as_deref().unwrap_or(&wanted.name).replace('\\', "/").to_ascii_lowercase();
        let index = (0..zip.len())
            .find(|i| zip.name_for_index(*i).and_then(|r| r.ok()).is_some_and(|n| n.replace('\\', "/").to_ascii_lowercase() == path))
            .ok_or_else(|| tr!("O pacote de {name} não tem o {file}.", name = def.label, file = wanted.name))?;
        let entry = zip.by_index(index).map_err(|e| e.to_string())?;
        // Read into memory before the hash check: never more than a runtime file can be.
        if entry.size() > 512 << 20 {
            return Err(tr!("O {file} de {name} é grande demais para ser o do fabricante.", file = wanted.name, name = def.label));
        }
        let mut bytes = Vec::new();
        entry.take(512 << 20).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if wanted.sha256.as_ref().is_some_and(|sha| !sha256(&bytes).eq_ignore_ascii_case(sha)) {
            return Err(tr!("O {file} de {name} não confere com o publicado pelo fabricante.", file = wanted.name, name = def.label));
        }
        out.push((wanted.clone(), bytes));
    }
    Ok(out)
}

fn write_all(dir: &Path, def: &RuntimeDef, files: Vec<(RuntimeFile, Vec<u8>)>) -> Result<(), String> {
    for (file, bytes) in files {
        let target = def.target(dir, &file);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| install::io_message(&e))?;
        }
        let tmp = target.with_extension("imagic-tmp");
        std::fs::write(&tmp, &bytes).map_err(|e| install::io_message(&e))?;
        std::fs::rename(&tmp, &target).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            install::io_message(&e)
        })?;
    }
    Ok(())
}

pub async fn install(
    client: &reqwest::Client,
    downloads: &Path,
    name: &str,
    def: &RuntimeDef,
    dir: &Path,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<(), String> {
    let mut picked = Vec::new();
    let mut temp = Vec::new();
    let sources: Vec<(String, Option<String>, Option<&RuntimeFile>)> = match &def.archive {
        Some(a) => vec![(a.url.clone(), a.sha256.clone(), None)],
        None => def.files.iter().map(|f| (f.url.clone().unwrap_or_default(), f.sha256.clone(), Some(f))).collect(),
    };
    let result = async {
        for (url, sha, file) in &sources {
            let base = url.rsplit('/').next().unwrap_or("file");
            let tag = sha.as_deref().map_or("sem-hash", |s| &s[..12]);
            let local = downloads.join(install::download_name(&format!("runtime-{}", name.replace('@', "-")), tag, base));
            temp.push(local.clone());
            install::download(client, url, &local, None, &mut progress).await?;
            // An archive without its own hash is still safe to open: each file taken from it is checked in pick_files.
            if let Some(sha) = sha.clone() {
                let check = local.clone();
                tokio::task::spawn_blocking(move || install::verify(&check, None, Some(&sha)))
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|_| tr!("O download de {name} não confere com o publicado pelo fabricante.", name = def.label))?;
            }
            match file {
                Some(f) => picked.push(((*f).clone(), std::fs::read(&local).map_err(|e| e.to_string())?)),
                None => {
                    let (zip, def) = (local.clone(), def.clone());
                    picked = tokio::task::spawn_blocking(move || pick_files(&zip, &def)).await.map_err(|e| e.to_string())??;
                }
            }
        }
        let (dir, def) = (dir.to_path_buf(), def.clone());
        tokio::task::spawn_blocking(move || write_all(&dir, &def, picked)).await.map_err(|e| e.to_string())?
    }
    .await;
    for t in temp {
        let _ = std::fs::remove_file(t);
    }
    result
}

pub fn winget_args(id: &str) -> Vec<String> {
    ["install", "--id", id, "--exact", "--silent", "--accept-package-agreements", "--accept-source-agreements"].map(String::from).to_vec()
}

/// Turns winget's exit code (codes from winget-cli doc/.../returnCodes.md) into a clear message.
pub fn winget_outcome(code: i32, output: &str) -> Result<(), String> {
    let hex = code as u32;
    let cancelled = tr!("A instalação foi cancelada: o pedido de permissão do Windows (UAC) foi negado ou fechado.");
    match hex {
        0 | 0x8A15_0061 | 0x8A15_010D | 0x8A15_002B => Ok(()),
        0x8A15_0014 => Err(tr!("O winget não achou o pacote. Atualize o Instalador de Aplicativo na Microsoft Store.")),
        0x8A15_0107 | 0x8A15_0008 | 0x8A15_0045 | 0x8A15_004B | 0x8A15_0086 | 0x8A15_006B => {
            Err(tr!("Sem conexão: o winget não conseguiu baixar da Microsoft. Confira a internet e tente de novo."))
        }
        0x8A15_010C | 0x8A15_0005 | 0x8A15_0077 => Err(cancelled),
        0x8A15_010A => Err(tr!("O Windows pede para reiniciar o PC antes. Reinicie e tente de novo.")),
        0x8A15_010F | 0x8A15_003A => Err(tr!("Uma política do Windows bloqueou a instalação.")),
        _ if output.contains("1223") || output.contains("1602") => Err(cancelled),
        _ => Err(tr!("O winget terminou com o código 0x{code}.", code = format!("{:08X}", hex))),
    }
}

/// Runs winget for one package; `run` starts the process and feeds each output line to the callback.
pub fn install_winget(
    w: &Winget,
    run: impl FnOnce(&[String], &mut dyn FnMut(&str)) -> std::io::Result<i32>,
    on_line: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let mut output = String::new();
    let code = run(&winget_args(&w.id), &mut |line| {
        output.push_str(line);
        output.push('\n');
        on_line(line);
    })
    .map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => tr!("O winget não está neste PC. Ele vem com o Instalador de Aplicativo da Microsoft Store."),
        std::io::ErrorKind::TimedOut => tr!("O winget não terminou em 10 minutos e foi encerrado. O pedido de permissão do Windows pode ter ficado atrás da janela: tente de novo e aprove o pedido (ele pisca na barra de tarefas)."),
        _ => tr!("Não deu para abrir o winget: {error}", error = e),
    })?;
    winget_outcome(code, &output)
}

/// Starts a program without a console window and streams its output lines (progress bars use `\r`).
/// After `limit` the process tree is killed and the result is `TimedOut`.
pub fn run_hidden(program: &str, args: &[String], limit: std::time::Duration, on_line: &mut dyn FnMut(&str)) -> std::io::Result<i32> {
    let mut command = std::process::Command::new(program);
    command.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn()?;
    let (pid, timed_out) = (child.id(), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let (finished, watch) = std::sync::mpsc::channel::<()>();
    let flag = timed_out.clone();
    std::thread::spawn(move || {
        if watch.recv_timeout(limit) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
            let mut kill = std::process::Command::new("taskkill");
            kill.args(["/PID", &pid.to_string(), "/T", "/F"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                kill.creation_flags(0x0800_0000);
            }
            let _ = kill.status();
        }
    });
    let mut stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(e) = stderr.as_mut() {
            let _ = e.read_to_string(&mut text);
        }
        text
    });
    let mut stdout = child.stdout.take().expect("piped");
    let (mut buf, mut chunk) = (Vec::new(), [0u8; 4096]);
    let mut emit = |bytes: &[u8]| {
        let line = String::from_utf8_lossy(bytes);
        let line = line.trim();
        if !line.is_empty() && !line.chars().all(|c| "-\\|/ █▒".contains(c)) {
            on_line(line);
        }
    };
    loop {
        let n = stdout.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        for &b in &chunk[..n] {
            if b == b'\n' || b == b'\r' {
                emit(&buf);
                buf.clear();
            } else {
                buf.push(b);
            }
        }
    }
    emit(&buf);
    for line in errors.join().unwrap_or_default().lines() {
        emit(line.as_bytes());
    }
    let code = child.wait()?.code().unwrap_or(-1);
    drop(finished);
    if timed_out.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(std::io::ErrorKind::TimedOut.into());
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;
    use std::io::Write;

    fn sha(b: &[u8]) -> String {
        sha256(b)
    }

    fn manifest(nvidia_sha: &str, sdl_sha: &str, archive_sha: &str, url: &str) -> Manifest {
        let raw = format!(
            r#"{{"version":1,
            "runtimes":{{
              "dlss":{{"label":"DLSS","nvidiaOnly":true,"folder":"dlss","files":[{{"name":"nvngx_dlss.dll","url":"{url}/dlss.dll","sha256":"{nvidia_sha}"}}]}},
              "sdl3":{{"label":"SDL3","archive":{{"url":"{url}/sdl.zip","sha256":"{archive_sha}"}},"files":[{{"name":"SDL3.dll","from":"lib/x64/SDL3.dll","sha256":"{sdl_sha}"}}]}},
              "evil":{{"label":"X","files":[{{"name":"x.dll","url":"https://example.com/x.dll","sha256":"{nvidia_sha}"}}]}}
            }},
            "ports":[
              {{"id":"p","name":"P","repo":"a/p","subdir":"p","runtimeDir":"bin","variants":{{"any":{{"asset":"p.zip"}}}},"runtimes":["dlss","sdl3","fsr"]}},
              {{"id":"q","name":"Q","repo":"a/q","subdir":"q","variants":{{"any":{{"asset":"q.zip"}}}},"runtimes":["sdl3"]}}
            ]}}"#
        );
        Manifest::parse(raw.as_bytes()).unwrap()
    }

    fn zip_with(path: &Path, files: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (n, b) in files {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(b).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn selects_runtimes_by_port_and_card() {
        let m = manifest(&"a".repeat(64), &"b".repeat(64), &"c".repeat(64), "https://github.com/NVIDIA/DLSS/raw/abc");
        assert!(!m.runtimes.contains_key("evil"), "sources outside the makers' hosts are dropped");
        let p = m.port("p").unwrap();
        let names = |v: Vendor| wanted(p, &m.runtimes, v).into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        assert_eq!(names(Vendor::Nvidia), ["dlss", "sdl3"]);
        assert_eq!(names(Vendor::Amd), ["sdl3"]);
        assert!(wanted(m.port("q").unwrap(), &m.runtimes, Vendor::Nvidia).is_empty(), "no runtimeDir, links only");
        let game = tempfile::tempdir().unwrap();
        let s = status(p, &m.runtimes, Vendor::Amd, Some(game.path()));
        assert_eq!(s.iter().map(|x| (x.name.as_str(), x.auto, x.applies, x.present)).collect::<Vec<_>>(), [
            ("dlss", false, false, Some(false)),
            ("sdl3", true, true, Some(false)),
            ("fsr", false, true, Some(false))
        ]);
        std::fs::create_dir_all(game.path().join("p/bin")).unwrap();
        std::fs::write(game.path().join("p/bin/SDL3.dll"), b"x").unwrap();
        assert_eq!(status(p, &m.runtimes, Vendor::Amd, Some(game.path()))[1].present, Some(true));
        assert_eq!(status(p, &m.runtimes, Vendor::Amd, None)[1].present, None);
    }

    #[test]
    fn picks_and_checks_files_inside_archive() {
        let dir = tempfile::tempdir().unwrap();
        let z = dir.path().join("sdl.zip");
        zip_with(&z, &[("README.txt", b"r"), ("lib/x64/SDL3.dll", b"sdl")]);
        let m = manifest(&"a".repeat(64), &sha(b"sdl"), &"c".repeat(64), "https://github.com/libsdl-org/SDL/raw/x");
        let def = &m.runtimes["sdl3"];
        let got = pick_files(&z, def).unwrap();
        assert_eq!((got[0].0.name.as_str(), got[0].1.as_slice()), ("SDL3.dll", &b"sdl"[..]));
        let bad = manifest(&"a".repeat(64), &"0".repeat(64), &"c".repeat(64), "https://github.com/libsdl-org/SDL/raw/x");
        assert!(pick_files(&z, &bad.runtimes["sdl3"]).unwrap_err().contains("não confere"));
        zip_with(&z, &[("other.dll", b"sdl")]);
        assert!(pick_files(&z, def).unwrap_err().contains("não tem"));
    }

    #[tokio::test]
    async fn installs_from_archive_and_direct_file_with_mocked_http() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let z = dir.path().join("src.zip");
        zip_with(&z, &[("lib/x64/SDL3.dll", b"sdl")]);
        let zip_bytes = std::fs::read(&z).unwrap();
        server.mock("GET", "/sdl.zip").with_body(zip_bytes.clone()).create_async().await;
        server.mock("GET", "/dlss.dll").with_body("dlss").create_async().await;
        let m = manifest(&sha(b"dlss"), &sha(b"sdl"), &sha(&zip_bytes), "https://github.com/libsdl-org/SDL/raw/x");
        let mut defs = m.runtimes.clone();
        for def in defs.values_mut() {
            if let Some(a) = def.archive.as_mut() {
                a.url = format!("{}/sdl.zip", server.url());
            }
            for f in def.files.iter_mut().filter(|f| f.url.is_some()) {
                f.url = Some(format!("{}/dlss.dll", server.url()));
            }
        }
        let client = install::download_client();
        let downloads = dir.path().join("dl");
        let target = dir.path().join("game/p/bin");
        install(&client, &downloads, "sdl3", &defs["sdl3"], &target, |_, _| {}).await.unwrap();
        install(&client, &downloads, "dlss", &defs["dlss"], &target, |_, _| {}).await.unwrap();
        assert_eq!(std::fs::read(target.join("SDL3.dll")).unwrap(), b"sdl");
        assert_eq!(std::fs::read(target.join("dlss/nvngx_dlss.dll")).unwrap(), b"dlss");
        assert_eq!(std::fs::read_dir(&downloads).unwrap().count(), 0, "downloads are cleaned up");

        defs.get_mut("dlss").unwrap().files[0].sha256 = Some("0".repeat(64));
        let err = install(&client, &downloads, "dlss", &defs["dlss"], &dir.path().join("other"), |_, _| {}).await;
        assert!(err.unwrap_err().contains("não confere"));
        assert!(!dir.path().join("other").exists(), "nothing is written when the hash fails");
    }

    #[test]
    fn recipe_validation_rejects_foreign_hosts_unknown_steps_and_escaping_paths() {
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let catalog = |key: &str, folder: &str, url: &str, name: &str| {
            format!(r#"{{"version":1,"runtimes":{{"{key}":{{"label":"L","folder":"{folder}","files":[{{"name":"{name}","url":"{url}","sha256":"{a}"}}]}}}}}}"#)
        };
        let kept = |raw: String| Manifest::parse(raw.as_bytes()).unwrap().runtimes.len();
        assert_eq!(kept(catalog("dlss", "dlss", "https://github.com/NVIDIA/DLSS/raw/x/a.dll", "a.dll")), 1);
        assert_eq!(kept(catalog("agility@1.621.0", "D3D12", "https://github.com/NVIDIA/DLSS/raw/x/a.dll", "a.dll")), 1, "versioned key of a known kind");
        assert_eq!(kept(catalog("dlss", "dlss", "https://github.com/someone/DLSS/raw/x/a.dll", "a.dll")), 0, "github outside the makers");
        assert_eq!(kept(catalog("dlss", "dlss", "https://example.com/a.dll", "a.dll")), 0, "host outside the list");
        assert_eq!(kept(catalog("dlss", "dlss", "http://github.com/NVIDIA/DLSS/raw/x/a.dll", "a.dll")), 0, "plain http");
        assert_eq!(kept(catalog("xess", "xess", "https://github.com/NVIDIA/DLSS/raw/x/a.dll", "a.dll")), 0, "unknown runtime kind");
        assert_eq!(kept(catalog("dlss", "../dlss", "https://github.com/NVIDIA/DLSS/raw/x/a.dll", "a.dll")), 0, "folder outside the port");
        assert_eq!(kept(catalog("dlss", "dlss", "https://github.com/NVIDIA/DLSS/raw/x/a.dll", "..\\\\a.dll")), 0, "file outside the port");
        for evil in [
            "https://github.com/microsoft/%2e%2e/attacker/evil/releases/download/v1/x.dll",
            "https://github.com/NVIDIA/DLSS/../../attacker/evil/raw/x/a.dll",
            "https://github.com/NVIDIA/other/raw/x/a.dll",
            "https://github.com/NVIDIA-RTX/Streamline@evil.example/x/a.dll",
            "https://github.com:444/NVIDIA/DLSS/raw/x/a.dll",
            "https://api.nuget.org/v3-flatcontainer/evil.package/1.0.0/evil.package.1.0.0.nupkg",
        ] {
            assert_eq!(kept(catalog("dlss", "dlss", evil, "a.dll")), 0, "{evil}");
        }

        let archive = |archive_sha: &str, file_sha: &str| {
            format!(
                r#"{{"version":1,"runtimes":{{"agility":{{"label":"L","archive":{{"url":"https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/1.0.0/microsoft.direct3d.d3d12.1.0.0.nupkg"{archive_sha}}},"files":[{{"name":"D3D12Core.dll"{file_sha}}}]}}}}}}"#
            )
        };
        assert_eq!(kept(archive(&format!(r#","sha256":"{b}""#), "")), 1, "covered by the archive hash");
        assert_eq!(kept(archive("", &format!(r#","sha256":"{a}""#))), 0, "a NuGet package always needs its own SHA-256");
        assert_eq!(kept(archive("", "")), 0, "nothing pinned, nothing written");

        let port = |extra: &str| {
            let raw = format!(r#"{{"version":1,"ports":[{{"id":"p","name":"P","repo":"a/p","variants":{{"any":{{"asset":"p.zip"}}}}{extra}}}]}}"#);
            Manifest::parse(raw.as_bytes()).unwrap().ports.len()
        };
        let winget = |id: &str, check: &str| {
            let raw = format!(r#"{{"version":1,"ports":[{{"id":"p","name":"P","repo":"a/p","variants":{{"any":{{"asset":"p.zip"}}}},"winget":[{{"id":"{id}","label":"VC++","check":"{check}"}}]}}]}}"#);
            Manifest::parse(raw.as_bytes()).unwrap().ports[0].winget.len()
        };
        assert_eq!(winget("Microsoft.VCRedist.2015+.x64", "{windows}\\\\System32\\\\vcruntime140_1.dll"), 1);
        assert_eq!(winget("Google.Chrome", "{windows}\\\\x.dll"), 0, "winget only for Microsoft packages");
        assert_eq!(winget("Microsoft.X & calc", "{windows}\\\\x.dll"), 0, "no shell text in the id");
        assert_eq!(winget("Microsoft.VCRedist.2015+.x64", "C:\\\\x.dll"), 0, "check only under known roots");
        assert_eq!(winget("Microsoft.VCRedist.2015+.x64", "{windows}\\\\..\\\\x.dll"), 0, "check cannot climb");
        assert_eq!(port(r#","runtimeDir":"..\\\\x""#), 0, "runtime folder outside the port");
        assert_eq!(port(r#","script":"x.ps1""#), 1, "unknown keys are ignored, never run");
    }

    fn vc() -> Winget {
        Winget { id: "Microsoft.VCRedist.2015+.x64".into(), label: "VC++".into(), check: "{windows}\\System32\\kernel32.dll".into() }
    }

    #[test]
    fn winget_runs_the_fixed_command_and_explains_failures() {
        let mut seen = vec![];
        let mut lines = vec![];
        let ok = install_winget(
            &vc(),
            |args, on| {
                seen = args.to_vec();
                on("Instalado com êxito");
                Ok(0)
            },
            &mut |l| lines.push(l.to_string()),
        );
        assert!(ok.is_ok());
        assert_eq!(
            seen.join(" "),
            "install --id Microsoft.VCRedist.2015+.x64 --exact --silent --accept-package-agreements --accept-source-agreements"
        );
        assert_eq!(lines, ["Instalado com êxito"]);
        let code = |c: u32, out: &'static str| install_winget(&vc(), move |_, on| { on(out); Ok(c as i32) }, &mut |_| {});
        assert!(code(0x8A15_0061, "").is_ok(), "already installed is fine");
        assert!(code(0x8A15_0107, "").unwrap_err().contains("Sem conexão"));
        assert!(code(0x8A15_010C, "").unwrap_err().contains("UAC"));
        assert!(code(0x8A15_0108, "Installer failed with exit code: 1223").unwrap_err().contains("UAC"));
        assert!(code(0x8A15_0115, "").unwrap_err().contains("0x8A150115"));
        let missing = install_winget(&vc(), |_, _| Err(std::io::ErrorKind::NotFound.into()), &mut |_| {});
        assert!(missing.unwrap_err().contains("Instalador de Aplicativo"));
    }

    #[test]
    fn winget_rows_show_presence_from_the_system() {
        let mut p = Manifest::parse(br#"{"version":1,"ports":[{"id":"p","name":"P","repo":"a/p","variants":{"any":{"asset":"p.zip"}}}]}"#).unwrap().ports.remove(0);
        p.winget = vec![vc(), Winget { check: "{windows}\\System32\\imagic-nope.dll".into(), ..vc() }];
        let rows = status(&p, &Default::default(), Vendor::Amd, None);
        assert_eq!(rows.iter().map(|r| (r.winget, r.present)).collect::<Vec<_>>(), [(true, Some(true)), (true, Some(false))]);
        assert_eq!(rows[0].source.as_deref(), Some("Microsoft"));
    }

    #[cfg(windows)]
    #[test]
    fn hidden_process_streams_lines_and_exit_code() {
        let mut lines = vec![];
        let code = run_hidden("cmd", &["/c".into(), "echo um&& echo dois 1>&2&& exit 3".into()], std::time::Duration::from_secs(60), &mut |l| lines.push(l.to_string())).unwrap();
        assert_eq!((code, lines), (3, vec!["um".to_string(), "dois".to_string()]));
        assert_eq!(run_hidden("imagic-no-such-program", &[], std::time::Duration::from_secs(5), &mut |_| {}).unwrap_err().kind(), std::io::ErrorKind::NotFound);
        let start = std::time::Instant::now();
        let hung = run_hidden("cmd", &["/c".into(), "ping -n 30 127.0.0.1 >nul".into()], std::time::Duration::from_secs(2), &mut |_| {});
        assert_eq!(hung.unwrap_err().kind(), std::io::ErrorKind::TimedOut, "a hung winget is killed");
        assert!(start.elapsed() < std::time::Duration::from_secs(20));
        let msg = install_winget(&vc(), |_, _| Err(std::io::ErrorKind::TimedOut.into()), &mut |_| {}).unwrap_err();
        assert!(msg.contains("atrás da janela"), "{msg}");
    }

    // Real download of the new recipes from the makers (network): cargo test real_recipes -- --ignored
    #[tokio::test]
    #[ignore]
    async fn real_recipes() {
        let m = Manifest::parse(crate::config::EMBEDDED_MANIFEST.as_bytes()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let client = install::download_client();
        for name in ["agility@1.621.0", "agility@1.614.1", "streamline@sixmoon"] {
            install(&client, &dir.path().join("dl"), name, &m.runtimes[name], &dir.path().join("port"), |_, _| {}).await.unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        assert!(dir.path().join("port/nvidia-sdk/Streamline/bin/x64/sl.dlss_d.dll").is_file());
    }
}
