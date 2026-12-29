use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};

/// A save location from the manifest, always a subfolder (never a whole base folder):
/// - `{portDir}\<1+ folders>`: inside the port's own folder;
/// - `%<PREFIX>DATA_DIR%\<1+ folders>` or `%<PREFIX>HOME%\...`: the port's own variable, `PREFIX` from its `envPrefixes`;
/// - `%LOCALAPPDATA%\<2+ folders>`.
/// Anything else (`%USERPROFILE%`, `%APPDATA%`, `%SystemRoot%`, absolute paths, `..`) is refused.
pub fn valid_template(t: &str, prefixes: &[String]) -> bool {
    let (rest, min) = if let Some(r) = t.strip_prefix("{portDir}") {
        (r, 1)
    } else if let Some((var, r)) = t.strip_prefix('%').and_then(|r| r.split_once('%')) {
        let own = prefixes.iter().any(|p| !p.is_empty() && var.starts_with(p.as_str()) && (var.ends_with("_DATA_DIR") || var.ends_with("_HOME")) && var.len() > p.len());
        match var {
            "LOCALAPPDATA" => (r, 2),
            _ if own && var.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') => (r, 1),
            _ => return false,
        }
    } else {
        return false;
    };
    let rest = rest.trim_start_matches(['\\', '/']);
    !rest.is_empty() && crate::manifest::safe_relative(rest) && rest.split(['\\', '/']).count() >= min
}

/// The path with links and junctions resolved; for a folder that does not exist yet, its nearest existing parent is resolved.
fn real(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut cur = path.to_path_buf();
    loop {
        if let Ok(c) = std::fs::canonicalize(&cur) {
            return rest.iter().rev().fold(c, |acc: PathBuf, part: &std::ffi::OsString| acc.join(part));
        }
        match (cur.file_name().map(|n| n.to_os_string()), cur.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                cur = parent.to_path_buf();
            }
            _ => return path.to_path_buf(),
        }
    }
}

fn lower(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
}

/// Refuses a restore target that is a drive root, or that is (or holds) a protected folder:
/// the game, the user profile, the launcher's own data. Compared after resolving links.
pub fn guard(target: &Path, protected: &[PathBuf]) -> Result<(), String> {
    let t = real(target);
    let refuse = || Err(tr!("Recusado: {path} não é uma pasta só de saves.", path = target.display()));
    if t.parent().is_none() || t.components().count() < 3 {
        return refuse();
    }
    let tl = lower(&t);
    for p in protected.iter().filter(|p| !p.as_os_str().is_empty()) {
        let pl = lower(&real(p));
        if pl == tl || pl.starts_with(&format!("{tl}\\")) || pl.starts_with(&format!("{tl}/")) {
            return refuse();
        }
    }
    Ok(())
}

fn expand(t: &str, port_dir: &Path, env: &impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let (base, rest) = match t.strip_prefix("{portDir}") {
        Some(r) => (port_dir.to_path_buf(), r),
        None => {
            let (var, r) = t.strip_prefix('%')?.split_once('%')?;
            (PathBuf::from(env(var).filter(|v| !v.is_empty())?), r)
        }
    };
    let rest = rest.trim_start_matches(['\\', '/']);
    Some(if rest.is_empty() { base } else { base.join(rest.replace('/', "\\")) })
}

/// The first candidate that exists, in the order the port looks; if none exists yet, the first
/// one that can be resolved (where the first save will go).
pub fn resolve(candidates: &[String], port_dir: &Path, env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let all: Vec<PathBuf> = candidates.iter().filter_map(|t| expand(t, port_dir, &env)).collect();
    all.iter().find(|p| p.is_dir()).or(all.first()).cloned()
}

/// Save folders inside `root`: the ones named like the title id that any port of our list uses
/// (`titles`). Covers a port whose save folder we do not know. Links are not followed.
pub fn inside(root: &Path, titles: &std::collections::BTreeSet<String>) -> Vec<PathBuf> {
    let (mut found, mut stack) = (vec![], vec![(root.to_path_buf(), 0)]);
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            if !std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir() && !crate::install::is_link(&m)) {
                continue;
            }
            if titles.contains(&e.file_name().to_string_lossy().to_ascii_lowercase()) {
                found.push(e.path());
            } else if depth < 6 {
                stack.push((e.path(), depth + 1));
            }
        }
    }
    found.sort();
    found
}

/// The last folder of a save path of the list ("7952987A").
pub fn title(template: &str) -> Option<String> {
    template.rsplit(['\\', '/']).next().filter(|t| !t.is_empty() && !t.contains(['%', '{'])).map(str::to_ascii_lowercase)
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub name: String,
    pub created: u64,
    pub reason: String,
    pub size: u64,
    /// Name the person gave it; kept beside the zips, which are never rewritten.
    pub label: Option<String>,
}

const NAMES: &str = "nomes.json";
const MAX_LABEL: usize = 60;

/// File name of a backup, then the name the person gave it. `Err` when the file is there but
/// cannot be read: then nothing rotates and nothing is written over it.
fn labels(dir: &Path) -> Result<std::collections::BTreeMap<String, String>, String> {
    let path = dir.join(NAMES);
    let unreadable = || tr!("Não foi possível ler os nomes dos backups em {path}. Mova esse arquivo para outro lugar e tente de novo.", path = path.display());
    match std::fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(_) => Err(unreadable()),
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| unreadable()),
    }
}

/// Names a backup, or takes the name away (empty). A named backup never rotates out.
pub fn set_label(dir: &Path, name: &str, label: &str) -> Result<(), String> {
    if !safe_name(name) || !dir.join(name).is_file() {
        return Err(tr!("Esse backup não existe mais."));
    }
    let label = label.trim();
    if label.chars().count() > MAX_LABEL || label.chars().any(char::is_control) {
        return Err(tr!("O nome do backup pode ter até {max} letras, sem caracteres de controle.", max = MAX_LABEL));
    }
    let mut all = labels(dir)?;
    all.retain(|file, _| dir.join(file).is_file());
    match label.is_empty() {
        true => all.remove(name),
        false => all.insert(name.into(), label.into()),
    };
    let body = serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?;
    crate::cache::atomic_write(&dir.join(NAMES), &body).map_err(io)
}

// The port's scratch folder is not part of the save.
const SKIP: &[&str] = &["temp", "tmp"];

fn files(root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            let Ok(rel) = p.strip_prefix(root) else { continue };
            let rel = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            if p.is_dir() {
                if dir != root || !SKIP.contains(&rel.to_ascii_lowercase().as_str()) {
                    stack.push(p);
                }
            } else {
                out.push((rel, p));
            }
        }
    }
    out.sort();
    out
}

fn fingerprint(files: &[(String, PathBuf)]) -> String {
    let mut size = 0;
    let mut newest = 0;
    for (_, p) in files {
        if let Ok(m) = std::fs::metadata(p) {
            size += m.len();
            newest = newest.max(m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos()));
        }
    }
    format!("imagic-saves {}:{size}:{newest}", files.len())
}

fn parse(name: &str, size: u64) -> Option<Backup> {
    let stem = name.strip_suffix(".zip")?;
    let (created, reason) = stem.split_once('-')?;
    let reason = reason.split('~').next().unwrap_or(reason);
    Some(Backup { name: name.into(), created: created.parse().ok()?, reason: reason.into(), size, label: None })
}

/// Newest first.
pub fn list(dir: &Path) -> Vec<Backup> {
    let mut out: Vec<Backup> = std::fs::read_dir(dir)
        .map(|r| r.flatten().filter_map(|e| parse(&e.file_name().to_string_lossy(), e.metadata().map(|m| m.len()).unwrap_or(0))).collect())
        .unwrap_or_default();
    out.sort_by(|a, b| b.created.cmp(&a.created).then(b.name.cmp(&a.name)));
    let mut names = labels(dir).unwrap_or_default();
    for b in &mut out {
        b.label = names.remove(&b.name);
    }
    out
}

/// Backups the launcher makes on its own; only these rotate, and not once named. Manual and imported ones stay until deleted.
const AUTOMATIC: &[&str] = &["jogar", "atualizar", "restaurar"];

pub fn prune(dir: &Path, keep: usize) {
    // Without the names we cannot tell which ones must stay: none goes.
    if labels(dir).is_err() {
        return;
    }
    for old in list(dir).into_iter().filter(|b| b.label.is_none() && AUTOMATIC.contains(&b.reason.as_str())).skip(keep.max(1)) {
        let _ = std::fs::remove_file(dir.join(old.name));
    }
}

fn free_name(dir: &Path, now: u64, reason: &str) -> PathBuf {
    let mut path = dir.join(format!("{now}-{reason}.zip"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{now}-{reason}~{n}.zip"));
        n += 1;
    }
    path
}

fn io(e: std::io::Error) -> String {
    crate::install::io_message(&e)
}

/// Zips the save folder into `dir`. Automatic backups (`manual: false`) are skipped when nothing
/// changed since the last one. Returns `None` when there is nothing to save.
pub fn backup(src: &Path, dir: &Path, reason: &str, manual: bool, now: u64, keep: usize) -> Result<Option<Backup>, String> {
    let found = files(src);
    if found.is_empty() {
        return Ok(None);
    }
    let print = fingerprint(&found);
    if !manual {
        let last = list(dir).into_iter().next().and_then(|b| zip::ZipArchive::new(std::fs::File::open(dir.join(&b.name)).ok()?).ok().map(|z| z.comment().to_vec()));
        if last.as_deref() == Some(print.as_bytes()) {
            return Ok(None);
        }
    }
    std::fs::create_dir_all(dir).map_err(io)?;
    let path = free_name(dir, now, reason);
    let part = path.with_extension("part");
    let written = (|| -> Result<(), String> {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&part).map_err(io)?);
        let options = zip::write::SimpleFileOptions::default().large_file(true);
        for (rel, p) in &found {
            zip.start_file(rel.as_str(), options).map_err(|e| e.to_string())?;
            std::io::copy(&mut std::fs::File::open(p).map_err(io)?, &mut zip).map_err(io)?;
        }
        zip.set_comment(print).map_err(|e| e.to_string())?;
        zip.finish().map_err(|e| e.to_string())?.flush().map_err(io)?;
        std::fs::rename(&part, &path).map_err(io)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(tr!("Não foi possível fazer o backup dos saves: {error}", error = e));
    }
    prune(dir, keep);
    Ok(parse(&path.file_name().unwrap_or_default().to_string_lossy(), std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0)))
}

/// A backup is a non-empty zip whose every path stays inside the save folder.
fn check_zip(path: &Path) -> Result<zip::ZipArchive<std::fs::File>, String> {
    let mut archive = std::fs::File::open(path).ok().and_then(|f| zip::ZipArchive::new(f).ok()).ok_or_else(|| tr!("Esse arquivo não é um .zip válido."))?;
    if archive.is_empty() {
        return Err(tr!("O .zip está vazio."));
    }
    for i in 0..archive.len() {
        if archive.by_index(i).map_err(|e| e.to_string())?.enclosed_name().is_none() {
            return Err(tr!("O .zip tem um caminho que sai da pasta de saves. Recusado."));
        }
    }
    Ok(archive)
}

/// Puts the backup in place of the save folder in one rename. The current folder is never deleted:
/// it is moved aside to `<pasta>.antes-de-restaurar-<hora>`. On any failure the folder stays as it was.
pub fn restore(zip_path: &Path, target: &Path, protected: &[PathBuf], now: u64) -> Result<(), String> {
    guard(target, protected)?;
    let mut archive = check_zip(zip_path)?;
    let staged = PathBuf::from(format!("{}.restaurando", target.display()));
    let _ = std::fs::remove_dir_all(&staged);
    let extracted = (|| -> Result<(), String> {
        std::fs::create_dir_all(&staged).map_err(io)?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
            let Some(rel) = entry.enclosed_name() else { continue };
            let out = staged.join(rel);
            if entry.is_dir() {
                std::fs::create_dir_all(&out).map_err(io)?;
                continue;
            }
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(io)?;
            }
            std::io::copy(&mut entry, &mut std::fs::File::create(&out).map_err(io)?).map_err(io)?;
        }
        Ok(())
    })();
    if let Err(e) = extracted {
        let _ = std::fs::remove_dir_all(&staged);
        return Err(e);
    }
    swap(&staged, target, "antes-de-restaurar", now)
}

/// Puts `staged` where `target` is. The current folder is never deleted: it goes to
/// `<pasta>.<label>-<hora>`. On any failure it stays as it was.
pub fn swap(staged: &Path, target: &Path, label: &str, now: u64) -> Result<(), String> {
    if !target.exists() {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        return crate::install::rename(staged, target).map_err(io);
    }
    let mut aside = PathBuf::from(format!("{}.{label}-{now}", target.display()));
    let mut n = 2;
    while aside.exists() {
        aside = PathBuf::from(format!("{}.{label}-{now}~{n}", target.display()));
        n += 1;
    }
    if let Err(e) = crate::install::rename(target, &aside) {
        let _ = std::fs::remove_dir_all(staged);
        return Err(io(e));
    }
    if let Err(e) = crate::install::rename(staged, target) {
        let _ = crate::install::rename(&aside, target);
        let _ = std::fs::remove_dir_all(staged);
        return Err(io(e));
    }
    Ok(())
}

pub fn import(file: &Path, dir: &Path, now: u64, keep: usize) -> Result<Backup, String> {
    check_zip(file)?;
    std::fs::create_dir_all(dir).map_err(io)?;
    let path = free_name(dir, now, "importado");
    std::fs::copy(file, &path).map_err(io)?;
    prune(dir, keep);
    parse(&path.file_name().unwrap_or_default().to_string_lossy(), std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0)).ok_or(tr!("Nome inválido."))
}

/// Only names this module writes: no path can come in from the screen.
pub fn safe_name(name: &str) -> bool {
    parse(name, 0).is_some() && !name.contains(['/', '\\']) && !name.contains("..")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(var: &str) -> Option<String> {
        (var == "LOCALAPPDATA").then(|| "C:\\Local".into())
    }

    #[test]
    fn save_folders_of_a_port_we_know_nothing_about_are_found_inside_it() {
        let dir = tempfile::tempdir().unwrap();
        for d in ["p/data/7952987A/saves", "p/User/deep/7952987a", "p/data/other", "outside/7952987A"] {
            std::fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        let link = dir.path().join("p").join("link");
        std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(dir.path().join("outside")).output().unwrap();
        let titles = [r"%LOCALAPPDATA%\larp\data\7952987A", "{portDir}", "%X%"].iter().filter_map(|t| title(t)).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(titles.iter().collect::<Vec<_>>(), ["7952987a"]);
        let mut found: Vec<String> = inside(&dir.path().join("p"), &titles).iter().map(|p| p.strip_prefix(dir.path()).unwrap().to_string_lossy().replace('\\', "/")).collect();
        found.sort();
        assert_eq!(found, ["p/User/deep/7952987a", "p/data/7952987A"]);
        let _ = std::fs::remove_dir(&link);
    }

    #[test]
    fn templates_only_allow_save_subfolders() {
        let larp = ["LARP_".to_string()];
        assert!(valid_template("{portDir}\\data\\7952987A", &larp));
        assert!(valid_template("%LOCALAPPDATA%\\larp\\data\\7952987A", &larp));
        assert!(valid_template("%LARP_DATA_DIR%\\7952987A", &larp));
        assert!(valid_template("%LARP_HOME%\\data\\7952987A", &larp));
        for bad in [
            "C:\\Windows",
            "%USERPROFILE%",
            "%USERPROFILE%\\Documents\\x",
            "%APPDATA%\\larp\\data",
            "%SystemRoot%\\System32\\x",
            "%LOCALAPPDATA%",
            "%LOCALAPPDATA%\\larp",
            "%LOCALAPPDATA%\\..\\x\\y",
            "%LARP_DATA_DIR%",
            "%VICTORY_DATA_DIR%\\7952987A",
            "%LARP_PATH%\\x",
            "{portDir}",
            "%BAD VAR%\\x",
        ] {
            assert!(!valid_template(bad, &larp), "{bad}");
        }
    }

    #[test]
    fn guard_refuses_broad_or_protected_targets() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("Users").join("voce");
        let game = dir.path().join("Jogos").join("Jogo");
        let launcher = profile.join("AppData").join("Roaming").join("ImagicTheLauncher");
        for p in [&game, &launcher] {
            std::fs::create_dir_all(p).unwrap();
        }
        let protected = [profile.clone(), game.clone(), launcher.clone()];
        let saves = profile.join("AppData").join("Local").join("larp").join("data").join("7952987A");
        assert!(guard(&saves, &protected).is_ok(), "a folder that does not exist yet is fine");
        assert!(guard(&profile, &protected).is_err(), "the profile itself");
        assert!(guard(&profile.join("AppData"), &protected).is_err(), "holds the launcher data");
        assert!(guard(dir.path().join("Jogos").as_path(), &protected).is_err(), "holds the game");
        assert!(guard(&game, &protected).is_err());
        assert!(guard(Path::new("C:\\"), &protected).is_err(), "drive root");
        let link = dir.path().join("link");
        // A junction to the game folder is refused like the folder itself (needs no admin rights).
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&game).output().map(|o| o.status.success()).unwrap_or(false);
        assert!(made, "junction created for the test");
        assert!(guard(&link, &protected).is_err(), "links are resolved before comparing");
        let zip = dir.path().join("b.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&zip).unwrap());
        w.start_file("slot0", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b"x").unwrap();
        w.finish().unwrap();
        assert!(restore(&zip, &profile, &protected, 1).is_err());
        assert!(profile.join("AppData").is_dir(), "a refused restore touches nothing");
        let _ = std::fs::remove_dir(&link);
    }

    #[test]
    fn templates_resolve_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let port = dir.path().join("vodka");
        let list = ["%LARP_DATA_DIR%\\7952987A".to_string(), "{portDir}\\data\\7952987A".into(), "%LOCALAPPDATA%\\larp\\data\\7952987A".into()];
        assert_eq!(resolve(&list, &port, env), Some(port.join("data\\7952987A")), "nothing exists yet: the first resolvable one");
        let portable = port.join("data").join("7952987A");
        std::fs::create_dir_all(&portable).unwrap();
        assert_eq!(resolve(&list[1..], &port, env), Some(portable));
        assert_eq!(resolve(&list[2..], &port, env), Some(PathBuf::from("C:\\Local\\larp\\data\\7952987A")));
    }

    #[test]
    fn backup_skips_unchanged_and_keeps_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("7952987A");
        std::fs::create_dir_all(saves.join("saves/0001/default/v1")).unwrap();
        std::fs::create_dir_all(saves.join("temp")).unwrap();
        std::fs::write(saves.join("saves/0001/default/v1/slot0"), b"one").unwrap();
        std::fs::write(saves.join("settings.ini"), b"x").unwrap();
        std::fs::write(saves.join("temp/junk"), b"j").unwrap();
        let backups = dir.path().join("backups");
        assert_eq!(backup(&dir.path().join("none"), &backups, "jogar", false, 1, 10).unwrap(), None);
        let first = backup(&saves, &backups, "jogar", false, 100, 3).unwrap().unwrap();
        assert_eq!((first.created, first.reason.as_str()), (100, "jogar"));
        let z = zip::ZipArchive::new(std::fs::File::open(backups.join(&first.name)).unwrap()).unwrap();
        assert_eq!(z.len(), 2, "the temp folder is left out");
        assert_eq!(backup(&saves, &backups, "jogar", false, 101, 3).unwrap(), None, "nothing changed");
        assert!(backup(&saves, &backups, "manual", true, 101, 3).unwrap().is_some(), "a manual backup always happens");
        for t in 102..106 {
            std::fs::write(saves.join("saves/0001/default/v1/slot0"), t.to_string()).unwrap();
            backup(&saves, &backups, "jogar", false, t, 3).unwrap().unwrap();
        }
        let created: Vec<u64> = list(&backups).iter().map(|b| b.created).collect();
        assert_eq!(created, [105, 104, 103, 101], "automatic backups never push out the manual one");
    }

    #[test]
    fn a_named_backup_never_rotates_and_the_zip_is_not_touched() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("7952987A");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("slot0"), b"one").unwrap();
        let backups = dir.path().join("b");
        let first = backup(&saves, &backups, "jogar", false, 100, 1).unwrap().unwrap();
        let before = std::fs::read(backups.join(&first.name)).unwrap();
        assert!(set_label(&backups, &first.name, "a\tb").is_err());
        assert!(set_label(&backups, &first.name, &"x".repeat(61)).is_err());
        assert!(set_label(&backups, "..\\1-jogar.zip", "x").is_err());
        assert!(set_label(&backups, "1-jogar.zip", "x").is_err(), "no such backup");
        set_label(&backups, &first.name, " Antes da missão do banco ").unwrap();
        assert_eq!(std::fs::read(backups.join(&first.name)).unwrap(), before);
        assert_eq!(backup(&saves, &backups, "jogar", false, 101, 1).unwrap(), None, "the fingerprint still counts");
        for t in 102..105 {
            std::fs::write(saves.join("slot0"), t.to_string()).unwrap();
            backup(&saves, &backups, "jogar", false, t, 1).unwrap().unwrap();
        }
        let got: Vec<(u64, Option<String>)> = list(&backups).into_iter().map(|b| (b.created, b.label)).collect();
        assert_eq!(got, [(104, None), (100, Some("Antes da missão do banco".into()))]);
        std::fs::write(backups.join(NAMES), b"{ broken").unwrap();
        std::fs::write(saves.join("slot0"), b"more").unwrap();
        backup(&saves, &backups, "jogar", false, 105, 1).unwrap().unwrap();
        assert_eq!(list(&backups).len(), 3, "with the names unreadable nothing rotates");
        assert!(set_label(&backups, &first.name, "y").is_err());
        std::fs::remove_file(backups.join(NAMES)).unwrap();
        set_label(&backups, &first.name, "y").unwrap();
        set_label(&backups, &first.name, "").unwrap();
        prune(&backups, 1);
        assert_eq!(list(&backups).len(), 1, "without a name it rotates again");
    }

    #[test]
    fn uninstall_backup_is_written_even_unchanged_and_never_rotates() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("7952987A");
        std::fs::create_dir_all(saves.join("saves")).unwrap();
        std::fs::write(saves.join("saves/SGTA60000"), b"slot").unwrap();
        let backups = dir.path().join("backups");
        backup(&saves, &backups, "atualizar", false, 100, 2).unwrap().unwrap();
        // Same call as port_uninstall: the folder is about to go, so it is written even if unchanged.
        let gone = backup(&saves, &backups, "desinstalar", true, 101, 2).unwrap().unwrap();
        for t in 102..106 {
            std::fs::write(saves.join("saves/SGTA60000"), t.to_string()).unwrap();
            backup(&saves, &backups, "jogar", false, t, 2).unwrap().unwrap();
        }
        assert!(list(&backups).iter().any(|b| b.name == gone.name), "the uninstall backup stays");
        assert_eq!(list(&backups).len(), 3, "only the automatic ones rotate");
    }

    #[test]
    fn restore_swaps_folder_and_refuses_bad_zips() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("slot0"), b"old").unwrap();
        let backups = dir.path().join("b");
        let b = backup(&saves, &backups, "manual", true, 1, 10).unwrap().unwrap();
        std::fs::write(saves.join("slot0"), b"new").unwrap();
        std::fs::write(saves.join("slot1"), b"extra").unwrap();
        restore(&backups.join(&b.name), &saves, &[], 9).unwrap();
        assert_eq!(std::fs::read(saves.join("slot0")).unwrap(), b"old");
        assert!(!saves.join("slot1").exists());
        let aside = dir.path().join("saves.antes-de-restaurar-9");
        assert_eq!(std::fs::read(aside.join("slot1")).unwrap(), b"extra", "the folder in place is moved aside, never deleted");
        assert!(!dir.path().join("saves.restaurando").exists());

        let evil = dir.path().join("evil.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&evil).unwrap());
        w.start_file("../escape", zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b"x").unwrap();
        w.finish().unwrap();
        assert!(restore(&evil, &saves, &[], 10).is_err());
        assert!(import(&evil, &backups, 5, 10).is_err());
        std::fs::write(dir.path().join("not.zip"), b"hello").unwrap();
        assert!(import(&dir.path().join("not.zip"), &backups, 5, 10).is_err());
        assert_eq!(std::fs::read(saves.join("slot0")).unwrap(), b"old", "a refused zip changes nothing");

        let moved = dir.path().join("elsewhere.zip");
        std::fs::copy(backups.join(&b.name), &moved).unwrap();
        let imported = import(&moved, &backups, 7, 10).unwrap();
        assert_eq!(imported.reason, "importado");
        assert!(safe_name(&imported.name) && !safe_name("..\\1-x.zip") && !safe_name("notes.txt"));
        let fresh = dir.path().join("new-place").join("saves");
        restore(&backups.join(&imported.name), &fresh, &[], 11).unwrap();
        assert_eq!(std::fs::read(fresh.join("slot0")).unwrap(), b"old");
    }
}
