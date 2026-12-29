//! Disk space: the check before a download, the "Espaço em disco" numbers and their two clean-ups.

use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::State;

use crate::{config, install, settings, sixm, App, Res};

/// Every file below `root`, without following links or junctions.
pub fn walk(root: &Path) -> Vec<(PathBuf, std::fs::Metadata)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else { continue };
            if install::is_link(&meta) {
                continue;
            }
            if meta.is_dir() {
                stack.push(p);
            } else if let Ok(rel) = p.strip_prefix(root) {
                out.push((rel.to_path_buf(), meta));
            }
        }
    }
    out
}

pub fn size(root: &Path) -> u64 {
    walk(root).iter().map(|(_, m)| m.len()).sum()
}

/// The volume `path` sits on ("C:\") and the bytes this user can still write there.
pub fn free(path: &Path) -> Option<(String, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetVolumePathNameW};
    let there = path.ancestors().find(|p| p.exists())?;
    let wide: Vec<u16> = there.as_os_str().encode_wide().chain([0]).collect();
    let mut volume = [0u16; 300];
    unsafe { GetVolumePathNameW(PCWSTR(wide.as_ptr()), &mut volume) }.ok()?;
    let mut bytes = 0u64;
    unsafe { GetDiskFreeSpaceExW(PCWSTR(volume.as_ptr()), Some(&mut bytes), None, None) }.ok()?;
    let name = String::from_utf16_lossy(&volume[..volume.iter().position(|c| *c == 0)?]);
    Some((name, bytes))
}

pub fn readable(bytes: u64) -> String {
    let (value, unit) = match bytes {
        b if b >= 1 << 30 => (b as f64 / (1u64 << 30) as f64, "GB"),
        b => ((b as f64 / (1u64 << 20) as f64).max(0.1), "MB"),
    };
    crate::i18n::decimal(format!("{value:.1} {unit}"))
}

const MARGIN: u64 = 512 << 20;

/// What each disk needs for a port download: the rest of the package in the downloads folder; in the
/// game folder, the files unpacked beside the version in place (3x a zip), the person's own files
/// copied over to it (`carried`), plus a margin. The version kept for "voltar" is only renamed, so it
/// takes no new space.
pub fn download_needs<'a>(downloads: &'a Path, game: &'a Path, asset: u64, have: u64, zip: bool, carried: u64) -> [(&'a Path, u64); 2] {
    let unpacked = if zip { asset.saturating_mul(3) } else { asset };
    [(downloads, asset.saturating_sub(have)), (game, unpacked.saturating_add(carried).saturating_add(MARGIN))]
}

/// Refuses when a disk lacks room, saying how much and where. Needs on the same disk add up; a disk
/// whose free space cannot be read is not held against the person.
pub fn enough(needs: &[(&Path, u64)], free_of: impl Fn(&Path) -> Option<(String, u64)>) -> Result<(), String> {
    let mut disks: std::collections::BTreeMap<String, (u64, u64)> = Default::default();
    for (path, need) in needs {
        if let Some((disk, available)) = free_of(path) {
            let d = disks.entry(disk).or_insert((0, available));
            d.0 = d.0.saturating_add(*need);
        }
    }
    let short: Vec<String> = disks
        .into_iter()
        .filter(|(_, (need, available))| need > available)
        .map(|(disk, (need, available))| tr!("faltam {missing} no disco {disk} (precisa de {need}, há {free} livres)", missing = readable(need - available), disk = disk, need = readable(need), free = readable(available)))
        .collect();
    match short.is_empty() {
        true => Ok(()),
        false => Err(tr!("Espaço insuficiente: {list}. Libere espaço e tente de novo (veja Configurações > Espaço em disco).", list = short.join("; "))),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortSize {
    id: String,
    name: String,
    current: u64,
    previous: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Disk {
    name: String,
    free: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    ports: Vec<PortSize>,
    backups: u64,
    downloads: u64,
    disks: Vec<Disk>,
}

/// An installed port's folder and, when it is a single exe, that exe's file name.
struct Installed {
    id: String,
    name: String,
    dir: PathBuf,
    exe: Option<String>,
    keep_dirs: Vec<String>,
    /// The kept version is the one the person brought: no release to download it from again.
    brought: bool,
}

fn installed(app: &App) -> Vec<Installed> {
    let s = app.settings();
    let Some(game) = s.game_dir.clone() else { return vec![] };
    let manifest = app.manifest();
    let Some(installs) = s.installs.get(&settings::game_key(&game)) else { return vec![] };
    installs
        .iter()
        .filter_map(|(id, i)| {
            let (name, subdir, keep_dirs) = match manifest.port(id) {
                Some(p) => (p.name.clone(), p.subdir.clone(), crate::keep_dirs(p)),
                None if id == sixm::ID => ("6M".into(), sixm::SUBDIR.into(), vec![]),
                None => return None,
            };
            let dir = Path::new(&game).join(subdir);
            dir.is_dir().then(|| Installed { id: id.clone(), name, dir, exe: crate::exe_only(i), keep_dirs, brought: i.before.as_ref().is_some_and(|b| b.tag == crate::adopt::UNKNOWN) })
        })
        .collect()
}

fn beside(dir: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}.{suffix}", dir.display()))
}

/// The copies kept for "voltar": `<port>.old` (and a leftover `.old-prev`), or `<exe>.bak`.
fn previous_of(dir: &Path, exe: Option<&str>) -> Vec<PathBuf> {
    match exe {
        Some(name) => vec![dir.join(format!("{name}.bak"))],
        None => vec![beside(dir, "old"), beside(dir, "old-prev")],
    }
}

fn path_size(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(m) if install::is_link(&m) => 0,
        Ok(m) if m.is_dir() => size(path),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

#[tauri::command]
pub async fn disk_usage(app: State<'_, App>) -> Res<Usage> {
    let ports = installed(&app);
    let game = app.settings().game_dir.map(PathBuf::from);
    tokio::task::spawn_blocking(move || {
        let ports = ports
            .into_iter()
            .map(|p| {
                let previous = previous_of(&p.dir, p.exe.as_deref()).iter().map(|d| path_size(d)).sum();
                // The `.bak` of a single-exe port sits inside its folder: counted once, as previous.
                let inside = if p.exe.is_some() { previous } else { 0 };
                PortSize { current: size(&p.dir).saturating_sub(inside), previous, id: p.id, name: p.name }
            })
            .collect();
        let mut disks: Vec<Disk> = Vec::new();
        for path in game.into_iter().chain([install::downloads_dir()]) {
            if let Some((name, free)) = free(&path) {
                if !disks.iter().any(|d| d.name == name) {
                    disks.push(Disk { name, free });
                }
            }
        }
        Usage { ports, backups: size(&config::data_dir().join("backups")), downloads: size(&install::downloads_dir()), disks }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Deletes the files of our downloads folder (finished packages an install never used and `.part`).
fn clear_files(dir: &Path) -> (u64, usize) {
    let (mut freed, mut held) = (0, 0);
    let Ok(entries) = std::fs::read_dir(dir) else { return (0, 0) };
    for e in entries.flatten() {
        let Ok(meta) = std::fs::symlink_metadata(e.path()) else { continue };
        if meta.is_file() && !install::is_link(&meta) {
            match std::fs::remove_file(e.path()) {
                Ok(()) => freed += meta.len(),
                Err(_) => held += 1,
            }
        }
    }
    (freed, held)
}

#[tauri::command]
pub async fn downloads_clear(app: State<'_, App>) -> Res<String> {
    let _guard = app.claim(tr!("a limpeza dos downloads"), &tr!("Feche o jogo antes de limpar."))?;
    let (freed, held) = tokio::task::spawn_blocking(|| clear_files(&install::downloads_dir())).await.map_err(|e| e.to_string())?;
    match held {
        0 => Ok(format!("Downloads guardados apagados: {} liberados.", readable(freed))),
        n => Err(tr!("{n} arquivo(s) em uso por outro programa não saíram; {size} liberados.", n = n, size = readable(freed))),
    }
}

/// Files of a kept version that exist nowhere in the current one and are not the author's: saves or
/// mods the person only has there.
fn only_there(old: &Path, current: &Path, keep_dirs: &[String]) -> bool {
    let author = install::recorded_files(old);
    let dirs: Vec<String> = install::KEEP_DIRS.iter().map(|d| d.to_string()).chain(keep_dirs.iter().map(|d| d.replace('\\', "/").to_ascii_lowercase())).collect();
    walk(old).iter().any(|(rel, _)| {
        let name = rel.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
        // Inside any folder of saves or mods, or a save file anywhere.
        let user = name.ends_with(".sav") || dirs.iter().any(|d| name.starts_with(&format!("{d}/")) || name.contains(&format!("/{d}/")));
        user && !author.contains(&name) && !current.join(rel).exists()
    })
}

/// Removes the kept version of one port; `false` when it stays because it holds something unique.
fn clear_previous(dir: &Path, exe: Option<&str>, keep_dirs: &[String]) -> Result<(u64, bool), String> {
    let (mut freed, mut all) = (0, true);
    for path in previous_of(dir, exe) {
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if install::is_link(&meta) {
            continue;
        }
        if meta.is_dir() && only_there(&path, dir, keep_dirs) {
            all = false;
            continue;
        }
        let bytes = path_size(&path);
        // Half a version must never be left for "voltar" to put in place.
        match meta.is_dir() {
            true => install::discard(&path, &beside(dir, "trash"))?,
            false => std::fs::remove_file(&path).map_err(|e| install::io_message(&e))?,
        }
        freed += bytes;
    }
    Ok((freed, all))
}

#[tauri::command]
pub async fn previous_clear(app: State<'_, App>) -> Res<String> {
    let _guard = app.claim(tr!("a limpeza das versões anteriores"), &tr!("Feche o jogo antes de limpar."))?;
    let ports = installed(&app);
    tokio::task::spawn_blocking(move || {
        let (mut freed, mut kept) = (0, Vec::new());
        for p in ports {
            if p.brought && beside(&p.dir, "old").is_dir() {
                kept.push(p.name);
                continue;
            }
            let (bytes, all) = clear_previous(&p.dir, p.exe.as_deref(), &p.keep_dirs).map_err(|e| format!("{}: {e}", p.name))?;
            freed += bytes;
            if !all {
                kept.push(p.name);
            }
        }
        let note = match kept.is_empty() {
            true => String::new(),
            false => format!(" {}", tr!("A anterior de {names} ficou: tem saves ou mods que a atual não tem, ou é a que você trouxe.", names = kept.join(", "))),
        };
        Ok(tr!("Versões anteriores apagadas: {size} liberados.{note}", size = readable(freed), note = note))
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

    #[test]
    fn the_check_adds_up_needs_on_one_disk_and_says_how_much_is_missing() {
        let disk = |p: &Path| Some((p.to_string_lossy()[..3].to_string(), 3u64 << 30));
        let (downloads, game) = (Path::new("C:\\t"), Path::new("C:\\g"));
        let needs = download_needs(downloads, game, 1 << 30, 0, true, 0);
        let err = enough(&needs, disk).unwrap_err();
        assert!(err.contains("faltam 1,5 GB no disco C:\\"), "{err}");
        let needs = download_needs(downloads, Path::new("E:\\g"), 512 << 20, 0, true, 0);
        assert!(enough(&needs, disk).is_ok(), "each disk has room for its part");
        assert!(enough(&download_needs(downloads, game, 1 << 30, 0, true, 0), |_| None).is_ok(), "unknown free space never blocks");
        assert_eq!(download_needs(downloads, game, 100, 40, false, 7), [(downloads, 60), (game, 107 + MARGIN)]);
        assert_eq!(readable(5 << 20), "5,0 MB");
    }

    #[test]
    fn the_real_disk_answers() {
        let dir = tempfile::tempdir().unwrap();
        let (name, bytes) = free(&dir.path().join("not/there/yet")).unwrap();
        assert!(name.ends_with('\\') && bytes > 0, "{name} {bytes}");
    }

    #[test]
    fn walking_skips_junctions_and_cleaning_downloads_only_takes_files() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path().join("d/a.zip"), "1234");
        write(dir.path().join("d/sub/keep"), "1");
        write(dir.path().join("outside/big"), "123456789");
        let link = dir.path().join("d").join("link");
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(dir.path().join("outside")).output().unwrap();
        assert!(made.status.success());
        assert_eq!(size(&dir.path().join("d")), 5, "the junction is not followed");
        assert_eq!(clear_files(&dir.path().join("d")), (4, 0));
        assert!(dir.path().join("d/sub/keep").is_file() && dir.path().join("outside/big").is_file());
        let _ = std::fs::remove_dir(&link);
    }

    #[test]
    fn the_previous_version_stays_while_it_has_a_save_the_current_one_lost() {
        let dir = tempfile::tempdir().unwrap();
        let port = dir.path().join("p");
        write(port.join("p.exe"), "new");
        write(dir.path().join("p.old/p.exe"), "old");
        write(dir.path().join("p.old/data/1/slot"), "s");
        assert_eq!(clear_previous(&port, None, &[]).unwrap(), (0, false));
        assert!(dir.path().join("p.old/data/1/slot").is_file());
        write(port.join("data/1/slot"), "newer");
        assert_eq!(clear_previous(&port, None, &[]).unwrap(), (4, true));
        assert!(!dir.path().join("p.old").exists() && port.join("data/1/slot").is_file());
        // A file held by a program: the kept version stays whole.
        write(dir.path().join("p.old/p.exe"), "old");
        write(dir.path().join("p.old/z.dll"), "z");
        {
            use std::os::windows::fs::OpenOptionsExt;
            let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.path().join("p.old/z.dll")).unwrap();
            assert!(clear_previous(&port, None, &[]).is_err());
            assert!(dir.path().join("p.old/p.exe").is_file() && dir.path().join("p.old/z.dll").is_file());
            drop(held);
        }
        assert_eq!(clear_previous(&port, None, &[]).unwrap(), (4, true));
        // A single exe: only the .bak goes.
        write(port.join("p.exe.bak"), "older");
        assert_eq!(clear_previous(&port, Some("p.exe"), &[]).unwrap(), (5, true));
        assert!(port.join("p.exe").is_file() && !port.join("p.exe.bak").exists());
    }
}
