//! "Já tenho este port": records a port the person already has. A folder already where the launcher
//! installs is recorded as it is; one anywhere else is copied there. Nothing is moved or deleted.

use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, State};

use crate::manifest::Port;
use crate::settings::Install;
use crate::{config, install, saves, space, App, Progress, Res};

/// Tag of an adopted port: the launcher cannot tell which release the files are.
pub const UNKNOWN: &str = "desconhecida";

/// A folder bigger than this is not a port (a whole Downloads or a drive picked by mistake).
const MAX_BYTES: u64 = 20 << 30;
const MAX_FILES: usize = 50_000;

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// The folder the person picked, or the one inside it where the port starts.
    path: String,
    /// Where the port is (or will be) recorded.
    dest: String,
    in_place: bool,
    /// The manifest exe, relative to the port folder.
    exe: String,
    size: u64,
    files: usize,
}

/// The folder that holds the manifest's exe and the exe in it: `dir`, or one folder inside it (a zip
/// with a top folder). Saves and mods are looked for beside the exe, so the port folder starts there.
fn exe_in(dir: &Path, names: &[String]) -> Option<(PathBuf, String)> {
    let tops = std::fs::read_dir(dir).ok()?.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path());
    std::iter::once(dir.to_path_buf()).chain(tops).find_map(|base| names.iter().find(|n| base.join(n).is_file()).map(|n| (base.clone(), n.clone())))
}

fn inspect(picked: &Path, game: &Path, port: &Port, protected: &[PathBuf]) -> Result<Found, String> {
    if port.exe.is_empty() {
        return Err(tr!("Não sabemos qual é o programa deste port, então não dá para adotar uma pasta."));
    }
    let dest = game.join(&port.subdir);
    let real = |p: &Path| std::fs::canonicalize(p).map_err(|_| tr!("Essa pasta não existe mais."));
    let from = real(picked)?;
    let in_place = std::fs::canonicalize(&dest).is_ok_and(|d| d == from);
    if in_place {
        if std::fs::symlink_metadata(&dest).is_ok_and(|m| install::is_link(&m)) {
            return Err(tr!("A pasta do port é um atalho para outro lugar. Escolha a pasta de verdade."));
        }
    } else {
        if dest.exists() {
            return Err(tr!("Já existe uma pasta em {path}. Se o port está nela, escolha essa pasta.", path = dest.display()));
        }
        saves::guard(picked, protected).map_err(|_| tr!("Essa pasta é ampla demais. Escolha só a pasta do port."))?;
        let real_game = real(game)?;
        if from.starts_with(real_game.join(&port.subdir)) {
            return Err(tr!("Escolha a própria pasta do port, não uma pasta dentro dela."));
        }
        // The launcher deletes these on its own: never a source, or the copy would eat the original.
        if install::BESIDE.iter().any(|s| from.starts_with(real_game.join(format!("{}.{s}", port.subdir)))) {
            return Err(tr!("Essa pasta é uma cópia que o launcher guarda deste port e pode apagar. Copie para outro lugar e escolha a cópia."));
        }
    }
    let (base, exe) = exe_in(&from, &port.exe).ok_or_else(|| tr!("Essa pasta não tem o {exe}. Escolha a pasta onde está o programa do port.", exe = port.exe[0]))?;
    let inner = base.strip_prefix(&from).ok().filter(|r| !r.as_os_str().is_empty());
    if let (true, Some(top)) = (in_place, inner) {
        return Err(tr!("O port está dentro da pasta {from} e os saves dele não seriam achados. Mova o conteúdo dela para {to} e tente de novo.", from = top.display(), to = dest.display()));
    }
    let picked = &inner.map_or_else(|| picked.to_path_buf(), |top| picked.join(top));
    let files = space::walk(picked);
    let size = files.iter().map(|(_, m)| m.len()).sum();
    if !in_place && (files.len() > MAX_FILES || size > MAX_BYTES) {
        return Err(tr!("Essa pasta tem {size} em {count} arquivos: não parece só a pasta do port.", size = space::readable(size), count = files.len()));
    }
    Ok(Found { path: picked.to_string_lossy().into_owned(), dest: dest.to_string_lossy().into_owned(), in_place, exe, size, files: files.len() })
}

/// Copies the folder to `<port>.new` and renames it in place at the end; the original is only read.
fn copy_in(from: &Path, dest: &Path, mut progress: impl FnMut(u64)) -> Result<(), String> {
    let io = |e: std::io::Error| install::io_message(&e);
    let staged = PathBuf::from(format!("{}.new", dest.display()));
    install::clean_staged(dest);
    if staged.exists() {
        return Err(tr!("Já existe uma pasta em {path}, de uma instalação interrompida. Mova ou apague essa pasta e tente de novo.", path = staged.display()));
    }
    let copied = (|| {
        std::fs::create_dir_all(&staged).map_err(io)?;
        // Our mark: a launcher closed in the middle leaves a folder that the next start removes.
        std::fs::write(staged.join(install::STAGING), b"").map_err(io)?;
        let mut done = 0;
        for (rel, meta) in space::walk(from) {
            if rel.as_os_str() == install::STAGING {
                continue;
            }
            let out = staged.join(&rel);
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(io)?;
            }
            std::fs::copy(from.join(&rel), out).map_err(io)?;
            done += meta.len();
            progress(done);
        }
        std::fs::remove_file(staged.join(install::STAGING)).map_err(io)?;
        install::rename(&staged, dest).map_err(|e| install::swap_message(&e))
    })();
    if copied.is_err() {
        let _ = std::fs::remove_dir_all(&staged);
    }
    copied
}

fn record(game: &Path, port: &Port, exe: &str) -> Install {
    let exe = Path::new(&port.subdir).join(exe.replace('/', "\\"));
    Install {
        tag: UNKNOWN.into(),
        exe_sha256: install::sha256_file(&game.join(&exe)).ok(),
        exe: exe.to_string_lossy().into_owned(),
        // Named like a package so "voltar" after an update goes back by folder.
        asset: "adotado.zip".into(),
        size: 0,
        sha256: None,
        variant: "any".into(),
        previous: None,
        installed_at: config::now(),
        before: None,
    }
}

fn prepare(app: &App, id: &str) -> Res<(Port, PathBuf, Vec<PathBuf>)> {
    let port = app.port(id)?;
    let game = app.game_dir()?;
    if app.settings().install(id).is_some_and(|i| game.join(&i.exe).is_file()) {
        return Err(tr!("Este port já está instalado."));
    }
    let mut protected = crate::protected_dirs(&game, &port);
    let profile = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    protected.extend(["Downloads", "Desktop", "Documents"].map(|d| profile.join(d)));
    Ok((port, game, protected))
}

/// Asks for the folder and says what is in it; nothing changes. `None`: the dialog was closed.
#[tauri::command]
pub async fn adopt_pick(handle: AppHandle, app: State<'_, App>, id: String) -> Res<Option<Found>> {
    use tauri_plugin_dialog::DialogExt;
    let (port, game, protected) = prepare(&app, &id)?;
    tokio::task::spawn_blocking(move || {
        let Some(picked) = handle.dialog().file().set_title(tr!("Pasta onde está o {name}", name = port.name)).blocking_pick_folder() else {
            return Ok(None);
        };
        inspect(&picked.into_path().map_err(|e| e.to_string())?, &game, &port, &protected).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn adopt_confirm(handle: AppHandle, app: State<'_, App>, id: String, path: String) -> Res<Install> {
    let (port, game, protected) = prepare(&app, &id)?;
    let _guard = app.claim(tr!("a adoção do {name}", name = port.name), &tr!("Feche o jogo antes de adicionar um port."))?;
    install::writable(&game)?;
    let installed = tokio::task::spawn_blocking(move || {
        // Checked again: the path comes back from the screen.
        let found = inspect(Path::new(&path), &game, &port, &protected)?;
        if !found.in_place {
            space::enough(&[(&game, found.size)], space::free)?;
            let mut last = std::time::Instant::now();
            copy_in(Path::new(&found.path), &game.join(&port.subdir), |done| {
                if last.elapsed().as_millis() >= 100 || done == found.size {
                    last = std::time::Instant::now();
                    let _ = handle.emit("install-progress", Progress { id: port.id.clone(), phase: "copiando", done, total: Some(found.size) });
                }
            })?;
        }
        Ok::<_, String>(record(&game, &port, &found.exe))
    })
    .await
    .map_err(|e| e.to_string())??;
    app.update(|s| {
        s.record(&id, installed.clone());
        s.pinned.remove(&id);
    })?;
    Ok(installed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    #[test]
    fn a_folder_elsewhere_is_copied_and_the_original_stays() {
        let dir = tempfile::tempdir().unwrap();
        let (game, mine) = (dir.path().join("game"), dir.path().join("stuff").join("MyPort"));
        std::fs::create_dir_all(&game).unwrap();
        write(mine.join("Port-1.0/p.exe"), "exe");
        write(mine.join("Port-1.0/data/1/slot"), "save");
        let port = Port { id: "p".into(), subdir: "p".into(), exe: vec!["p.exe".into()], ..Default::default() };
        let protected = [game.clone()];
        let found = inspect(&mine, &game, &port, &protected).unwrap();
        assert_eq!((found.in_place, found.exe.as_str(), found.size, found.files), (false, "p.exe", 7, 2));
        assert_eq!(PathBuf::from(&found.path), mine.join("Port-1.0"), "the port starts where its exe is");
        assert!(inspect(dir.path(), &game, &port, &protected).is_err(), "holds the game folder");
        assert!(inspect(&game, &game, &port, &protected).is_err());
        let mut seen = 0;
        copy_in(Path::new(&found.path), &game.join("p"), |d| seen = d).unwrap();
        assert_eq!(seen, 7);
        assert!(mine.join("Port-1.0/p.exe").is_file() && game.join("p/data/1/slot").is_file());
        assert!(!game.join("p.new").exists() && !game.join("p").join(install::STAGING).exists());
        let i = record(&game, &port, &found.exe);
        assert_eq!((i.tag.as_str(), i.exe.as_str()), (UNKNOWN, "p\\p.exe"));
        assert!(i.exe_sha256.is_some());
        // The same rules as any install let it be uninstalled.
        assert!(install::uninstall_target(&game, "p", &i.exe, &[]).is_ok());
        assert!(inspect(&mine, &game, &port, &protected).is_err(), "there is already a port folder");
        let again = inspect(&game.join("p"), &game, &port, &protected).unwrap();
        assert!(again.in_place, "the folder where the launcher installs is recorded as it is");
    }

    #[test]
    fn the_copies_the_launcher_deletes_are_never_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        let port = Port { id: "p".into(), subdir: "p".into(), exe: vec!["p.exe".into()], ..Default::default() };
        for s in install::BESIDE {
            write(game.join(format!("p.{s}/p.exe")), "exe");
            write(game.join(format!("p.{s}/in/p.exe")), "exe");
            assert!(inspect(&game.join(format!("p.{s}")), &game, &port, &[]).unwrap_err().contains("pode apagar"), "{s}");
            assert!(inspect(&game.join(format!("p.{s}/in")), &game, &port, &[]).is_err(), "{s}");
        }
        // A finished `.new` left by a power cut is not deleted by an adoption either.
        let mine = dir.path().join("mine");
        write(mine.join("p.exe"), "mine");
        assert!(copy_in(&mine, &game.join("p"), |_| ()).unwrap_err().contains("interrompida"));
        assert!(game.join("p.new/p.exe").is_file());
        // In place, but one folder too deep: saves would not be found, so it is refused.
        write(game.join("p/Port-1.0/p.exe"), "exe");
        assert!(inspect(&game.join("p"), &game, &port, &[]).unwrap_err().contains("Port-1.0"));
    }

    #[test]
    fn without_the_exe_it_says_which_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let (game, mine) = (dir.path().join("game"), dir.path().join("a").join("b"));
        std::fs::create_dir_all(&game).unwrap();
        write(mine.join("other.exe"), "x");
        let port = Port { id: "p".into(), subdir: "p".into(), exe: vec!["bin/p.exe".into()], ..Default::default() };
        assert!(inspect(&mine, &game, &port, &[]).unwrap_err().contains("não tem o bin/p.exe"));
    }
}
