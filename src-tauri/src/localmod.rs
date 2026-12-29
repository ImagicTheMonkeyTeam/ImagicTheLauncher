//! A mod the person has as a file on this PC (.zip, .asi or .dll). The file is hostile input: only
//! what the port loads is written, only into its mods folder, and only from a layout we understand.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::install::{io_message, is_link, rename};
use crate::settings::ModInstall;

const MAX_BYTES: u64 = 256 << 20;
/// What a mod may be when the port's entry in our list says nothing.
const LOADABLE: &[&str] = &[".dll", ".asi"];
/// Settings a mod ships beside its library. They come along; alone they are not a mod.
const CONFIG: &[&str] = &[".ini", ".cfg", ".toml", ".json"];
/// Folders that are part of how some loader reads mods: never flattened as if they only wrapped the zip.
const STRUCTURE: &[&str] = &["scripts", "plugins", "bin", "x64"];
/// The file that was there before, put back when the mod is removed.
const BEFORE: &str = ".imagic-antes";
const NEW: &str = ".imagic-novo";
const REPLACED: &str = ".imagic-velho";

pub struct File {
    pub name: String,
    pub data: Vec<u8>,
}

pub struct Package {
    pub files: Vec<File>,
    /// In the zip but not a type the port loads: not copied.
    pub left_out: Vec<String>,
}

pub fn safe_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4);
    // ASCII only (as `mods::single_file`): the file system also folds the case of accented letters, our comparisons do not.
    !name.is_empty() && name.is_ascii() && name.len() <= 120 && !reserved && !name.ends_with(['.', ' ']) && !name.chars().any(|c| c.is_control() || "<>:\"/\\|?*{}".contains(c))
}

/// Name shown and record id ("pc:<name>", never a path) of the mod in `path`.
pub fn name_of(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().chars().filter(|c| !c.is_control() && !"/\\{}".contains(*c)).take(80).collect()).unwrap_or_default()
}

pub fn id_of(path: &Path) -> String {
    format!("pc:{}", name_of(path).to_lowercase())
}

fn loads(accept: &[String], name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    match accept.is_empty() {
        true => LOADABLE.iter().any(|e| lower.ends_with(e)),
        false => accept.iter().any(|e| lower.ends_with(&e.to_ascii_lowercase())),
    }
}

fn config(name: &str) -> bool {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name).to_ascii_lowercase();
    // Dot files and Windows' own folder settings are never a mod's.
    !name.starts_with('.') && name != "desktop.ini" && CONFIG.iter().any(|e| name.ends_with(e))
}

fn bad_name(name: &str) -> String {
    match name.is_ascii() {
        true => tr!("O Windows não aceita o nome {name}. Renomeie e tente de novo.", name = name),
        false => tr!("O nome {name} tem acento ou símbolo especial. Deixe só letras sem acento, números e espaços e tente de novo.", name = name),
    }
}

fn types(accept: &[String]) -> String {
    match accept.is_empty() {
        true => LOADABLE.join(" e "),
        false => accept.join(" e "),
    }
}

/// Reads what would be installed. `folder` is the name of the port's mods folder ("mods").
pub fn read(path: &Path, port_name: &str, accept: &[String], folder: &str) -> Result<Package, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lower = name.to_ascii_lowercase();
    let meta = std::fs::metadata(path).map_err(|e| io_message(&e))?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(tr!("O arquivo é grande demais para um mod (limite de 256 MB)."));
    }
    let wrong = || tr!("O {name} só carrega {types} da pasta de mods.", name = port_name, types = types(accept));
    if !lower.ends_with(".zip") {
        if !LOADABLE.iter().any(|e| lower.ends_with(e)) {
            return Err(tr!("Escolha um arquivo .zip, .asi ou .dll."));
        }
        if !loads(accept, &name) {
            return Err(wrong());
        }
        if !safe_name(&name) {
            return Err(bad_name(&name));
        }
        let data = std::fs::read(path).map_err(|e| io_message(&e))?;
        return Ok(Package { files: vec![File { name, data }], left_out: vec![] });
    }
    let file = std::fs::File::open(path).map_err(|e| io_message(&e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| tr!("O arquivo não é um .zip válido."))?;
    if zip.len() > 2000 {
        return Err(tr!("O zip tem arquivos demais para um mod."));
    }
    let entries = crate::install::zip_entries(&mut zip, meta.len())?;
    let inside: Vec<(usize, &str)> = entries.iter().enumerate().filter(|(_, (p, dir))| !dir && !p.starts_with("__MACOSX/")).map(|(i, (p, _))| (i, p.as_str())).collect();
    let wanted: Vec<(usize, &str)> = inside.iter().copied().filter(|(_, p)| loads(accept, p)).collect();
    if wanted.is_empty() {
        return Err(tr!("Não há nada no zip que o port carregue. {why}", why = wrong()));
    }
    let parents: std::collections::BTreeSet<String> = wanted.iter().map(|(_, p)| p.rsplit_once('/').map_or("", |(d, _)| d).to_ascii_lowercase()).collect();
    let folder = folder.to_ascii_lowercase();
    let parent = parents.iter().next().cloned().unwrap_or_default();
    // Accepted: files loose at the top, in "mods", or either of those inside one folder that holds the whole zip.
    let wraps = |w: &str| !w.contains('/') && !STRUCTURE.contains(&w) && inside.iter().all(|(_, p)| p.to_ascii_lowercase().starts_with(&format!("{w}/")));
    let known = parents.len() == 1
        && (parent.is_empty() || parent == folder || wraps(&parent) || parent.strip_suffix(&format!("/{folder}")).is_some_and(wraps));
    if !known {
        return Err(tr!("Não reconhecemos a organização deste zip. Aceitamos os arquivos soltos, numa pasta \"{folder}\" ou numa única pasta que envolva tudo. Siga as instruções do autor para instalar à mão.", folder = folder));
    }
    // Settings files in the very folder of what the port loads; loaded files first.
    let beside = |p: &str| config(p) && parents.contains(&p.rsplit_once('/').map_or("", |(d, _)| d).to_ascii_lowercase());
    let wanted: Vec<(usize, &str)> = wanted.iter().copied().chain(inside.iter().copied().filter(|(_, p)| !loads(accept, p) && beside(p))).collect();
    let mut files: Vec<File> = vec![];
    let mut total = 0u64;
    for (i, p) in &wanted {
        let file_name = p.rsplit('/').next().unwrap_or(p).to_string();
        if !safe_name(&file_name) {
            return Err(bad_name(&file_name));
        }
        if files.iter().any(|f| f.name.eq_ignore_ascii_case(&file_name)) {
            return Err(tr!("O zip tem um nome de arquivo repetido: {file_name}.", file_name = file_name));
        }
        let mut entry = zip.by_index(*i).map_err(|_| tr!("O zip está corrompido ou usa compressão que o launcher não abre."))?;
        total = total.saturating_add(entry.size());
        if total > MAX_BYTES {
            return Err(tr!("O mod descompactado é grande demais (limite de 256 MB)."));
        }
        let mut data = Vec::new();
        crate::install::copy_entry(&mut entry, &mut data, p).map_err(|_| tr!("O zip está corrompido ({p}).", p = p))?;
        files.push(File { name: file_name, data });
    }
    let left_out = inside.iter().filter(|(i, _)| !wanted.iter().any(|(w, _)| w == i)).map(|(_, p)| p.to_string()).collect();
    Ok(Package { files, left_out })
}

/// The mod that already wrote one of these files, if it is not `key` itself.
pub fn owner(installs: &BTreeMap<String, ModInstall>, key: &str, rels: &[String]) -> Result<(), String> {
    for (other, m) in installs.iter().filter(|(k, _)| k.as_str() != key) {
        if let Some(f) = m.files().find(|f| rels.iter().any(|r| r.to_lowercase() == f.to_lowercase())) {
            let name = m.from_pc.clone().unwrap_or_else(|| other.rsplit('/').next().unwrap_or(other).to_string());
            return Err(tr!("O arquivo {f} é do mod {name}. Remova esse mod antes.", f = f, name = name));
        }
    }
    Ok(())
}

/// A switched-off file the launcher did not write sits where the mod would go: removing or switching
/// the mod later would destroy it.
pub fn foreign_off(game: &Path, installs: &BTreeMap<String, ModInstall>, rels: &[String]) -> Result<(), String> {
    let ours = |rel: &str| installs.values().any(|m| m.files().any(|f| f.eq_ignore_ascii_case(rel)));
    match rels.iter().find(|r| !ours(r) && game.join(format!("{r}{}", crate::mods::OFF)).exists()) {
        Some(f) => Err(tr!("Já existe {file}{suffix} na pasta, e ele não veio do launcher. Ligue ou mova esse arquivo antes.", file = f, suffix = crate::mods::OFF)),
        None => Ok(()),
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

fn linked(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| is_link(&m))
}

pub struct Done {
    /// Every file of the mod, relative to the game folder.
    pub rels: Vec<String>,
    /// SHA-256 of each settings file as the mod shipped it.
    pub configs: BTreeMap<String, String>,
    /// Settings the person changed: theirs stayed.
    pub kept: Vec<String>,
}

/// The settings file at `rel` differs from what the mod shipped when it was installed (switched off or not).
pub fn edited(game: &Path, old: Option<&ModInstall>, rel: &str) -> bool {
    let Some((_, shipped)) = old.and_then(|o| o.configs.iter().find(|(k, _)| k.eq_ignore_ascii_case(rel))) else { return false };
    let path = game.join(rel);
    let path = if path.is_file() { path } else { with_suffix(&path, crate::mods::OFF) };
    // There but unreadable counts as changed: never written over.
    path.is_file() && crate::install::sha256_file(&path).map_or(true, |now| now != *shipped)
}

/// Writes the files into `dir` (inside `game`). All or nothing: a failure puts back what was there.
/// A settings file the person changed is not written over.
pub fn install(game: &Path, dir: &Path, package: &Package, old: Option<&ModInstall>) -> Result<Done, String> {
    let below = dir.strip_prefix(game).map_err(|_| tr!("Pasta de mods fora da pasta do jogo."))?;
    let mut walk = game.to_path_buf();
    for part in below.components() {
        walk.push(part);
        if linked(&walk) {
            return Err(tr!("{path} é um atalho para outro lugar (link ou junção). Nada foi gravado.", path = walk.display()));
        }
    }
    std::fs::create_dir_all(dir).map_err(|e| io_message(&e))?;
    let rels: Vec<String> = package.files.iter().map(|f| below.join(&f.name).to_string_lossy().into_owned()).collect();
    let ours = |rel: &str| old.is_some_and(|o| o.files().any(|f| f.eq_ignore_ascii_case(rel)));
    let mut kept: Vec<String> = rels.iter().filter(|r| edited(game, old, r)).cloned().collect();
    let writing: Vec<(&File, &String)> = package.files.iter().zip(&rels).filter(|(_, r)| !kept.contains(r)).collect();
    for (f, rel) in &writing {
        let dest = dir.join(&f.name);
        if linked(&dest) || linked(&with_suffix(&dest, NEW)) || dest.is_dir() {
            return Err(tr!("{path} é uma pasta ou um link. Nada foi gravado.", path = dest.display()));
        }
        if dest.is_file() && !ours(rel) && with_suffix(&dest, BEFORE).exists() {
            return Err(tr!("Já existe uma cópia guardada em {path}. Mova ou apague essa cópia e tente de novo.", path = with_suffix(&dest, BEFORE).display()));
        }
    }
    let mut done: Vec<(PathBuf, Option<PathBuf>)> = vec![];
    let write = |done: &mut Vec<(PathBuf, Option<PathBuf>)>| -> Result<(), String> {
        for (f, _) in &writing {
            std::fs::write(with_suffix(&dir.join(&f.name), NEW), &f.data).map_err(|e| io_message(&e))?;
        }
        for (f, rel) in &writing {
            let dest = dir.join(&f.name);
            let aside = dest.is_file().then(|| with_suffix(&dest, if ours(rel) { REPLACED } else { BEFORE }));
            if let Some(aside) = &aside {
                // Renaming would replace it, and it holds the file that was there before any mod.
                if !ours(rel) && aside.exists() {
                    return Err(tr!("Já existe uma cópia guardada em {path}. Mova ou apague essa cópia e tente de novo.", path = aside.display()));
                }
                rename(&dest, aside).map_err(|e| io_message(&e))?;
            }
            done.push((dest.clone(), aside));
            rename(&with_suffix(&dest, NEW), &dest).map_err(|e| io_message(&e))?;
        }
        Ok(())
    };
    let result = write(&mut done);
    for (f, _) in &writing {
        let _ = std::fs::remove_file(with_suffix(&dir.join(&f.name), NEW));
    }
    if let Err(e) = result {
        undo(done);
        return Err(e);
    }
    for (dest, _) in &done {
        let _ = std::fs::remove_file(with_suffix(dest, REPLACED));
    }
    let mut configs: BTreeMap<String, String> = package.files.iter().zip(&rels).filter(|(f, _)| config(&f.name)).map(|(f, r)| (r.clone(), hex::encode(Sha256::digest(&f.data)))).collect();
    let mut rels = rels.clone();
    // What the previous install of this mod wrote and this one does not.
    if let Some(old) = old {
        for f in old.files() {
            let (path, off) = (game.join(f), game.join(format!("{f}{}", crate::mods::OFF)));
            let new = rels.iter().any(|r| r.eq_ignore_ascii_case(f));
            if edited(game, Some(old), f) {
                // The mod is on again after this: their settings come back with it. Dropped by the
                // new version or not, they stay and remain part of the mod.
                if !path.is_file() {
                    let _ = rename(&off, &path);
                }
                if !new {
                    rels.push(f.clone());
                    configs.extend(old.configs.iter().filter(|(k, _)| k.eq_ignore_ascii_case(f)).map(|(k, v)| (k.clone(), v.clone())));
                    kept.push(f.clone());
                }
                continue;
            }
            let _ = std::fs::remove_file(off);
            if !new {
                let _ = remove(game, f);
            }
        }
    }
    Ok(Done { rels, configs, kept })
}

/// Undoes the renames of a failed install, last first.
fn undo(done: Vec<(PathBuf, Option<PathBuf>)>) {
    for (dest, aside) in done.into_iter().rev() {
        let _ = std::fs::remove_file(&dest);
        if let Some(aside) = aside {
            let _ = rename(&aside, &dest);
        }
    }
}

/// Deletes one file of a mod (switched off or not) and puts back what was there before it.
pub fn remove(game: &Path, rel: &str) -> Result<(), String> {
    let path = game.join(rel);
    for file in [path.clone(), with_suffix(&path, crate::mods::OFF)] {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io_message(&e)),
            _ => {}
        }
    }
    let before = with_suffix(&path, BEFORE);
    if before.is_file() {
        rename(&before, &path).map_err(|e| io_message(&e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_of(dir: &Path, files: &[(&str, &[u8])]) -> PathBuf {
        use std::io::Write;
        let path = dir.join("Cool Mod.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (name, body) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(body).unwrap();
        }
        z.finish().unwrap();
        path
    }

    fn names(p: &Package) -> Vec<&str> {
        p.files.iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn takes_only_known_layouts_and_types() {
        let dir = tempfile::tempdir().unwrap();
        let ok: [&[(&str, &[u8])]; 4] = [
            &[("a.asi", b"a"), ("readme.txt", b"r")],
            &[("mods/a.asi", b"a"), ("readme.txt", b"r")],
            &[("Cool-1.0/a.asi", b"a"), ("Cool-1.0/img/x.png", b"p")],
            &[("Cool-1.0/mods/a.asi", b"a"), ("Cool-1.0/README.md", b"r")],
        ];
        for files in ok {
            let p = read(&zip_of(dir.path(), files), "P", &[], "mods").unwrap();
            assert_eq!(names(&p), ["a.asi"]);
            assert_eq!(p.left_out.len(), 1);
        }
        let bad: [&[(&str, &[u8])]; 5] = [
            &[("scripts/a.asi", b"a")],
            &[("a.asi", b"a"), ("extra/b.asi", b"b")],
            &[("x/y/a.asi", b"a")],
            &[("Cool/a.asi", b"a"), ("other.txt", b"o")],
            &[("readme.txt", b"r")],
        ];
        for files in bad {
            assert!(read(&zip_of(dir.path(), files), "P", &[], "mods").is_err(), "{:?}", files.iter().map(|f| f.0).collect::<Vec<_>>());
        }
        for escape in ["../a.asi", "a.asi:s.dll", "CON.asi"] {
            assert!(read(&zip_of(dir.path(), &[(escape, b"a")]), "P", &[], "mods").is_err(), "{escape}");
        }
        let dll_only = vec![".dll".to_string()];
        assert_eq!(read(&zip_of(dir.path(), &[("a.asi", b"a")]), "Yotikz", &dll_only, "mods").err().unwrap(), "Não há nada no zip que o port carregue. O Yotikz só carrega .dll da pasta de mods.");
        let exe = dir.path().join("x.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        assert!(read(&exe, "P", &[], "mods").is_err());
        assert_eq!(id_of(Path::new("C:\\x\\Cool Mod.ZIP")), "pc:cool mod");
    }

    #[test]
    fn a_replaced_file_comes_back_on_removal() {
        let game = tempfile::tempdir().unwrap();
        let mods = game.path().join("p").join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("a.asi"), b"mine").unwrap();
        let package = |files: &[(&str, &[u8])]| Package { files: files.iter().map(|(n, d)| File { name: n.to_string(), data: d.to_vec() }).collect(), left_out: vec![] };
        let rels = install(game.path(), &mods, &package(&[("a.asi", b"new"), ("b.dll", b"b")]), None).unwrap().rels;
        assert_eq!(rels, ["p\\mods\\a.asi", "p\\mods\\b.dll"]);
        assert_eq!(std::fs::read(mods.join("a.asi")).unwrap(), b"new");
        let record = ModInstall { tag: "pc".into(), file: rels[0].clone(), sha256: None, off: false, extra: rels[1..].to_vec(), from_pc: Some("X".into()), configs: Default::default() };
        let again = install(game.path(), &mods, &package(&[("a.asi", b"v2")]), Some(&record)).unwrap().rels;
        assert_eq!(std::fs::read(mods.join("a.asi")).unwrap(), b"v2");
        assert!(!mods.join("b.dll").exists(), "a file the new version dropped is gone");
        for f in &again {
            remove(game.path(), f).unwrap();
        }
        assert_eq!(std::fs::read(mods.join("a.asi")).unwrap(), b"mine");
        assert_eq!(std::fs::read_dir(&mods).unwrap().count(), 1, "nothing of ours left behind");
        let installs: BTreeMap<String, ModInstall> = [("p/pc:x".to_string(), record)].into();
        assert!(owner(&installs, "p/other", &["P\\Mods\\A.asi".to_string()]).unwrap_err().contains("do mod X"));
        assert!(owner(&installs, "p/pc:x", &rels).is_ok());
        let off = vec!["p\\mods\\z.asi".to_string()];
        std::fs::write(mods.join("z.asi.off"), b"theirs").unwrap();
        assert!(foreign_off(game.path(), &installs, &off).is_err());
        assert!(foreign_off(game.path(), &installs, &rels).is_ok());
        std::fs::remove_file(mods.join("z.asi.off")).unwrap();
    }

    fn package(files: &[(&str, &[u8])]) -> Package {
        Package { files: files.iter().map(|(n, d)| File { name: n.to_string(), data: d.to_vec() }).collect(), left_out: vec![] }
    }

    fn record(done: &Done) -> ModInstall {
        ModInstall { tag: "pc".into(), file: done.rels[0].clone(), sha256: None, off: false, extra: done.rels[1..].to_vec(), from_pc: Some("X".into()), configs: done.configs.clone() }
    }

    #[test]
    fn settings_files_come_only_beside_a_library() {
        let dir = tempfile::tempdir().unwrap();
        let files: &[(&str, &[u8])] = &[
            ("Cool/mods/a.ini", b"i"),
            ("Cool/mods/b.json", b"j"),
            ("Cool/mods/a.asi", b"a"),
            ("Cool/mods/c.cfg", b"c"),
            ("Cool/mods/d.toml", b"t"),
            ("Cool/mods/readme.txt", b"r"),
            ("Cool/mods/desktop.ini", b"d"),
            ("Cool/mods/.imagic-6m.json", b"x"),
            ("Cool/manifest.json", b"m"),
        ];
        let p = read(&zip_of(dir.path(), files), "P", &[".asi".to_string()], "mods").unwrap();
        assert_eq!(names(&p), ["a.asi", "a.ini", "b.json", "c.cfg", "d.toml"]);
        assert_eq!(p.left_out.len(), 4);
        assert!(read(&zip_of(dir.path(), &[("a.ini", b"i")]), "P", &[], "mods").is_err());
        let alone = dir.path().join("a.ini");
        std::fs::write(&alone, b"i").unwrap();
        assert!(read(&alone, "P", &[], "mods").is_err());
    }

    #[test]
    fn settings_the_person_changed_survive_an_update() {
        let game = tempfile::tempdir().unwrap();
        let mods = game.path().join("mods");
        let read = |n: &str| std::fs::read(mods.join(n)).unwrap();
        let v1 = install(game.path(), &mods, &package(&[("a.asi", b"1"), ("a.ini", b"ini1"), ("b.cfg", b"cfg1"), ("c.json", b"j1")]), None).unwrap();
        std::fs::write(mods.join("a.ini"), b"mine").unwrap();
        std::fs::write(mods.join("c.json"), b"my json").unwrap();
        // Switched off before the update: the edited file waits as .off.
        for f in &v1.rels {
            crate::mods::switch(game.path(), f, false).unwrap();
        }
        let v2 = install(game.path(), &mods, &package(&[("a.asi", b"2"), ("a.ini", b"ini2"), ("b.cfg", b"cfg2")]), Some(&record(&v1))).unwrap();
        assert_eq!((read("a.asi"), read("a.ini"), read("b.cfg"), read("c.json")), (b"2".to_vec(), b"mine".to_vec(), b"cfg2".to_vec(), b"my json".to_vec()));
        assert_eq!(v2.kept, ["mods\\a.ini", "mods\\c.json"]);
        assert!(v2.rels.contains(&"mods\\c.json".to_string()), "still part of the mod");
        // Still theirs on the next update.
        let v3 = install(game.path(), &mods, &package(&[("a.asi", b"3"), ("a.ini", b"ini3")]), Some(&record(&v2))).unwrap();
        assert_eq!(read("a.ini"), b"mine");
        assert_eq!(v3.kept, ["mods\\a.ini", "mods\\c.json"]);
        for f in &v3.rels {
            remove(game.path(), f).unwrap();
        }
        assert_eq!(std::fs::read_dir(&mods).unwrap().count(), 0);
    }

    #[test]
    fn names_outside_ascii_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        for files in [&[("É.dll", b"a".as_slice())][..], &[("a.dll", b"a".as_slice()), ("é.ini", b"i")][..]] {
            assert!(read(&zip_of(dir.path(), files), "P", &[], "mods").err().unwrap().contains("acento"));
        }
        let single = dir.path().join("é.dll");
        std::fs::write(&single, b"MZ").unwrap();
        assert!(read(&single, "P", &[], "mods").err().unwrap().contains("acento"));
    }

    #[test]
    fn a_kept_original_is_never_renamed_over() {
        let game = tempfile::tempdir().unwrap();
        let mods = game.path().join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("a.asi"), b"original").unwrap();
        // The same name twice: the second rename would land on the copy the first one kept.
        let e = install(game.path(), &mods, &package(&[("a.asi", b"1"), ("a.asi", b"2")]), None).err().unwrap();
        assert!(e.contains("cópia guardada"), "{e}");
        assert_eq!(std::fs::read(mods.join("a.asi")).unwrap(), b"original");
        assert_eq!(std::fs::read_dir(&mods).unwrap().count(), 1);
    }

    #[test]
    fn a_failed_install_is_undone_last_first() {
        let dir = tempfile::tempdir().unwrap();
        let (dest, first, second) = (dir.path().join("a"), dir.path().join("1"), dir.path().join("2"));
        for (path, body) in [(&dest, "newest"), (&first, "original"), (&second, "middle")] {
            std::fs::write(path, body).unwrap();
        }
        undo(vec![(dest.clone(), Some(first)), (dest.clone(), Some(second))]);
        assert_eq!(std::fs::read_to_string(dest).unwrap(), "original");
    }
}
