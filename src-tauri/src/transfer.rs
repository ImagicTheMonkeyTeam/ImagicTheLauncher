//! "Trazer de outro port": copies one port's saves into another's save folder. The source is only
//! read; the destination is backed up first and swapped in whole.

use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::State;

use crate::manifest::Port;
use crate::{config, install, saves, space, App, Res};

/// Top-level files of a save folder that are the port's settings, not saves: the destination keeps its own.
const SETTINGS: &[&str] = &["ini", "cfg", "toml", "yaml", "yml", "txt", "log"];

fn is_save(rel: &Path) -> bool {
    let mut parts = rel.components();
    let Some(first) = parts.next() else { return false };
    let first = first.as_os_str().to_string_lossy().to_ascii_lowercase();
    match parts.next() {
        Some(_) => first != "temp" && first != "tmp",
        None => !first.rsplit_once('.').is_some_and(|(_, e)| SETTINGS.contains(&e)),
    }
}

struct Found {
    files: Vec<PathBuf>,
    size: u64,
    newest: u64,
}

fn found(dir: &Path) -> Found {
    let mut out = Found { files: vec![], size: 0, newest: 0 };
    for (rel, meta) in space::walk(dir) {
        if !is_save(&rel) {
            continue;
        }
        out.size += meta.len();
        let when = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        out.newest = out.newest.max(when);
        out.files.push(rel);
    }
    out
}

/// Where the port's saves go: the folder it already has; for a port with none yet, the port's own
/// default under `%LOCALAPPDATA%` before a portable folder inside the port.
fn target_dir(port: &Port, game: &Path, env: &impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let port_dir = game.join(&port.subdir);
    let dir = saves::resolve(&port.saves, &port_dir, env)?;
    if dir.is_dir() {
        return Some(dir);
    }
    let outside: Vec<String> = port.saves.iter().filter(|t| !t.starts_with("{portDir}")).cloned().collect();
    saves::resolve(&outside, &port_dir, env).or(Some(dir))
}

fn key(dir: &Path) -> String {
    std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf()).to_string_lossy().to_lowercase()
}

/// The folder name the game gives its saves (the title id): both ports must use the same one.
fn title(port: &Port) -> Option<String> {
    saves::title(port.saves.first()?)
}

/// Proven to be the same save format only when both ports are documented to read one same folder.
fn same_format(a: &Port, b: &Port) -> bool {
    a.saves.iter().any(|t| !t.starts_with("{portDir}") && b.saves.contains(t))
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    id: String,
    names: Vec<String>,
    dir: String,
    newest: u64,
    size: u64,
    same_format: bool,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Sources {
    dir: Option<String>,
    has_saves: bool,
    sources: Vec<Source>,
}

/// The other ports whose save folder is known and has saves, newest first. Ports sharing one folder
/// show once; a folder this port already reads is not a source.
fn sources_of(ports: &[Port], id: &str, game: &Path, env: &impl Fn(&str) -> Option<String>) -> Sources {
    let none = Sources { dir: None, has_saves: false, sources: vec![] };
    let Some(port) = ports.iter().find(|p| p.id == id) else { return none };
    let Some(dest) = target_dir(port, game, env) else { return none };
    let mine = key(&dest);
    let mut sources: Vec<(String, Source)> = Vec::new();
    for p in ports.iter().filter(|p| p.id != id && title(p) == title(port)) {
        let Some(dir) = saves::resolve(&p.saves, &game.join(&p.subdir), env).filter(|d| d.is_dir()) else { continue };
        let k = key(&dir);
        if nested(&k, &mine) {
            continue;
        }
        if let Some((_, s)) = sources.iter_mut().find(|(other, _)| *other == k) {
            s.names.push(p.name.clone());
            s.same_format |= same_format(port, p);
            continue;
        }
        let saves = found(&dir);
        if saves.files.is_empty() {
            continue;
        }
        sources.push((k, Source { id: p.id.clone(), names: vec![p.name.clone()], dir: dir.to_string_lossy().into_owned(), newest: saves.newest, size: saves.size, same_format: same_format(port, p) }));
    }
    sources.sort_by_key(|(_, s)| std::cmp::Reverse(s.newest));
    Sources { has_saves: !found(&dest).files.is_empty(), dir: Some(dest.to_string_lossy().into_owned()), sources: sources.into_iter().map(|(_, s)| s).collect() }
}

/// The same folder, or one inside the other.
fn nested(a: &str, b: &str) -> bool {
    Path::new(a).starts_with(b) || Path::new(b).starts_with(a)
}

fn io(e: std::io::Error) -> String {
    install::io_message(&e)
}

/// Builds the new folder beside the destination (its own settings plus the source's saves) and swaps
/// it in at the end: a failure in the middle leaves the destination as it was.
fn copy_saves(from: &Path, to: &Path, protected: &[PathBuf], now: u64) -> Result<(), String> {
    saves::guard(to, protected)?;
    if nested(&key(from), &key(to)) {
        return Err(tr!("Os dois ports usam a mesma pasta de saves: não há o que trazer."));
    }
    let source = found(from);
    if source.files.is_empty() {
        return Err(tr!("O port de origem não tem saves."));
    }
    let staged = PathBuf::from(format!("{}.trazendo", to.display()));
    let _ = std::fs::remove_dir_all(&staged);
    let built = (|| {
        std::fs::create_dir_all(&staged).map_err(io)?;
        let own = space::walk(to).into_iter().map(|(rel, _)| rel).filter(|r| !is_save(r) && r.components().count() == 1);
        for (root, rel) in own.map(|r| (to, r)).chain(source.files.into_iter().map(|r| (from, r))) {
            let out = staged.join(&rel);
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(io)?;
            }
            std::fs::copy(root.join(&rel), out).map_err(io)?;
        }
        saves::swap(&staged, to, "antes-de-trazer", now)
    })();
    if built.is_err() {
        let _ = std::fs::remove_dir_all(&staged);
    }
    built
}

fn env(var: &str) -> Option<String> {
    std::env::var(var).ok()
}

fn listed(app: &App) -> Vec<Port> {
    let manifest = app.manifest();
    manifest.ports.iter().filter(|p| manifest.blocked(&p.id).is_none()).cloned().collect()
}

#[tauri::command]
pub async fn saves_sources(app: State<'_, App>, id: String) -> Res<Sources> {
    let game = app.game_dir()?;
    let ports = listed(&app);
    tokio::task::spawn_blocking(move || sources_of(&ports, &id, &game, &env)).await.map_err(|e| e.to_string())
}

/// `true` when the saves this port had went to a backup first (it may have had none).
#[tauri::command]
pub async fn saves_transfer(app: State<'_, App>, id: String, from: String) -> Res<bool> {
    let port = app.port(&id)?;
    let _guard = app.claim(tr!("a cópia de saves para o {name}", name = port.name), &tr!("Feche o jogo antes de trazer saves."))?;
    let game = app.game_dir()?;
    let ports = listed(&app);
    let keep = app.backup_keep();
    let protected = crate::protected_dirs(&game, &port);
    tokio::task::spawn_blocking(move || {
        let list = sources_of(&ports, &id, &game, &env);
        let source = list.sources.iter().find(|s| s.id == from).ok_or_else(|| tr!("Esse port não tem saves para trazer."))?;
        let dest = list.dir.as_deref().map(PathBuf::from).ok_or_else(|| tr!("Não sabemos onde este port guarda os saves."))?;
        // Its own kind of backup ("trazer"): it never rotates out, and "Restaurar" undoes the copy.
        let kept = saves::backup(&dest, &crate::backups_dir(&id), "trazer", true, config::now(), keep)?.is_some();
        copy_saves(Path::new(&source.dir), &dest, &protected, config::now()).map(|()| kept)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    fn port(id: &str, saves: &[&str]) -> Port {
        Port { id: id.into(), name: id.to_uppercase(), subdir: id.into(), saves: saves.iter().map(|s| s.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn sources_skip_the_shared_folder_and_group_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("local");
        let env = |v: &str| (v == "LOCALAPPDATA").then(|| local.to_string_lossy().into_owned());
        let ports = [
            port("a", &["{portDir}\\data\\77", "%LOCALAPPDATA%\\a\\data\\77"]),
            port("b", &["%LOCALAPPDATA%\\larp\\data\\77"]),
            port("c", &["%LOCALAPPDATA%\\larp\\data\\77"]),
            port("other-title", &["%LOCALAPPDATA%\\larp\\data\\88"]),
            port("empty", &["%LOCALAPPDATA%\\empty\\data\\77"]),
        ];
        write(local.join("larp/data/77/saves/1/slot0"), "larp");
        write(local.join("larp/data/88/saves/slot"), "x");
        write(local.join("empty/data/77/settings.ini"), "only settings");
        let list = sources_of(&ports, "a", dir.path(), &env);
        assert!(!list.has_saves);
        assert_eq!(list.dir.as_deref().map(PathBuf::from), Some(local.join("a\\data\\77")), "the default folder, not a new portable one");
        assert_eq!(list.sources.len(), 1);
        assert_eq!((list.sources[0].names.clone(), list.sources[0].size, list.sources[0].same_format), (vec!["B".to_string(), "C".to_string()], 4, false));
        assert!(sources_of(&ports, "b", dir.path(), &env).sources.is_empty(), "c reads the same folder: nothing to bring");
        assert!(same_format(&ports[1], &ports[2]));
    }

    #[test]
    fn copy_keeps_the_destination_settings_and_never_touches_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        write(from.join("saves/1/slot0"), "theirs");
        write(from.join("settings.ini"), "their settings");
        write(from.join("temp/junk"), "j");
        write(to.join("saves/1/slot5"), "mine");
        write(to.join("settings.ini"), "my settings");
        let backups = dir.path().join("b");
        let b = saves::backup(&to, &backups, "trazer", true, 1, 3).unwrap().unwrap();
        copy_saves(&from, &to, &[], 9).unwrap();
        assert_eq!(std::fs::read_to_string(to.join("saves/1/slot0")).unwrap(), "theirs");
        assert_eq!(std::fs::read_to_string(to.join("settings.ini")).unwrap(), "my settings");
        assert!(!to.join("saves/1/slot5").exists() && !to.join("temp").exists());
        assert_eq!(std::fs::read_to_string(from.join("settings.ini")).unwrap(), "their settings");
        assert!(from.join("temp/junk").is_file());
        assert!(dir.path().join("to.antes-de-trazer-9/saves/1/slot5").is_file(), "moved aside, never deleted");
        // Undo is the usual "Restaurar".
        saves::restore(&backups.join(b.name), &to, &[], 10).unwrap();
        assert_eq!(std::fs::read_to_string(to.join("saves/1/slot5")).unwrap(), "mine");
        saves::prune(&backups, 1);
        assert_eq!(saves::list(&backups).len(), 1, "its backup does not rotate");
    }

    #[test]
    fn a_failure_in_the_middle_leaves_the_destination_alone() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        write(from.join("saves/a"), "1");
        write(from.join("saves/b"), "2");
        write(to.join("saves/mine"), "m");
        // Another program holding one of the source files: the copy fails half way.
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(from.join("saves/b")).unwrap();
        assert!(copy_saves(&from, &to, &[], 1).is_err());
        drop(held);
        assert!(to.join("saves/mine").is_file() && !to.join("saves/a").exists());
        assert!(!dir.path().join("to.trazendo").exists());
        assert!(copy_saves(&to, &to, &[], 1).is_err(), "same folder");
        assert!(copy_saves(&from, &to, std::slice::from_ref(&to), 1).is_err(), "a protected folder is refused");
    }
}
