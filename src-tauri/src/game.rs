use serde::Serialize;
use std::path::{Path, PathBuf};

pub const GAME_EXES: &[&str] = &["game_scarlett_master.exe"];
const REQUIRED: &[&str] = &[
    "XboxBvhBuilder.dll",
    "amd_fidelityfx_loader_xbox.dll",
    "libHttpClient.GDK.dll",
    "Bink2Scarlett.dll",
    "data.rpf",
    "packs.rpf",
    "script.rpf",
    "shaders.rpf",
];
const SKIP_ROOT: &[&str] = &["windows", "programdata", "users"];
const PARTIAL: &[&str] = &["crdownload", "part", "partial", "!qb", "!ut", "opdownload"];
const ARCHIVES: &[&str] = &["zip", "rar", "7z"];

pub fn game_exe(dir: &Path) -> Option<PathBuf> {
    GAME_EXES.iter().map(|e| dir.join(e)).find(|p| p.is_file())
}

pub fn is_game_dir(dir: &Path) -> bool {
    game_exe(dir).is_some()
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    let mut dirs: Vec<PathBuf> = entries.flatten().filter(|e| e.path().is_dir()).map(|e| e.path()).collect();
    dirs.sort();
    dirs
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn find_below(dir: &Path, depth: u32) -> Option<PathBuf> {
    if is_game_dir(dir) {
        return Some(dir.into());
    }
    if depth == 0 {
        return None;
    }
    subdirs(dir).into_iter().find_map(|d| find_below(&d, depth - 1))
}

fn attr(xml: &str, tag: &str, name: &str) -> Option<String> {
    let start = xml.find(&format!("<{tag} "))?;
    let element = &xml[start..start + xml[start..].find('>')?];
    let at = element.find(&format!(" {name}=\""))? + name.len() + 3;
    Some(element[at..at + element[at..].find('"')?].to_string())
}

fn executables(xml: &str) -> Vec<String> {
    xml.split("<Executable ").skip(1).filter_map(|e| attr(&format!("<Executable {e}"), "Executable", "Name")).collect()
}

/// One copy of the game found on the PC, as its `MicrosoftGame.config` describes it.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Copy {
    pub dir: String,
    pub title: Option<String>,
    pub version: Option<String>,
}

/// A folder is the game when its `MicrosoftGame.config` lists our exe and that exe is there.
/// Folders without the config (older dumps) still count when the exe is there.
pub fn copy_info(dir: &Path) -> Option<Copy> {
    let config = std::fs::read(dir.join("MicrosoftGame.config")).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
    let listed = match &config {
        Some(xml) => executables(xml).iter().any(|e| GAME_EXES.iter().any(|g| g.eq_ignore_ascii_case(e)) && dir.join(e).is_file()),
        None => is_game_dir(dir),
    };
    listed.then(|| Copy {
        dir: dir.to_string_lossy().into_owned(),
        title: config.as_deref().and_then(|x| attr(x, "ShellVisuals", "DefaultDisplayName")),
        version: config.as_deref().and_then(|x| attr(x, "Identity", "Version")),
    })
}

fn find_all(dir: &Path, depth: u32, deadline: std::time::Instant, out: &mut Vec<Copy>) {
    if std::time::Instant::now() > deadline {
        return;
    }
    if let Some(c) = copy_info(dir) {
        return out.push(c);
    }
    if depth == 0 {
        return;
    }
    for d in subdirs(dir) {
        let n = name(&d);
        if !n.starts_with('$') && n != "system volume information" && n != "node_modules" {
            find_all(&d, depth - 1, deadline, out);
        }
    }
}

/// Every copy of the game up to 3 folders deep on the given drives, within the time limit.
pub fn detect_in(roots: &[PathBuf], limit: std::time::Duration) -> Vec<Copy> {
    let deadline = std::time::Instant::now() + limit;
    let mut out = Vec::new();
    for root in roots {
        for dir in subdirs(root) {
            if !SKIP_ROOT.contains(&name(&dir).as_str()) {
                find_all(&dir, 2, deadline, &mut out);
            }
        }
    }
    out
}

pub fn detect() -> Vec<Copy> {
    let roots: Vec<PathBuf> = ('A'..='Z').map(|d| PathBuf::from(format!("{d}:\\"))).filter(|p| p.is_dir()).collect();
    detect_in(&roots, std::time::Duration::from_secs(40))
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub dir: Option<String>,
    pub message: Option<String>,
}

pub fn choose(picked: &Path) -> Choice {
    let found = |dir: PathBuf, message: Option<String>| Choice { dir: Some(dir.to_string_lossy().into_owned()), message };
    if is_game_dir(picked) {
        return found(picked.into(), None);
    }
    if picked.join("Cargo.toml").is_file() && picked.join("crates").is_dir() {
        return Choice {
            dir: None,
            message: Some(tr!("Essa pasta é o código-fonte de um port, não o jogo. Escolha a pasta do jogo.")),
        };
    }
    if let Some(dir) = find_below(picked, 2) {
        return found(dir, None);
    }
    if let Some(dir) = picked.ancestors().skip(1).take(2).find(|d| is_game_dir(d)) {
        return found(dir.into(), Some(tr!("Essa pasta fica dentro da pasta do jogo. Usamos a pasta do jogo.")));
    }
    Choice { dir: None, message: Some(tr!("Não achamos o game_scarlett_master.exe nessa pasta.")) }
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub blocking: bool,
    pub text: String,
}

fn starts_with(path: &Path, magic: &[u8]) -> Option<bool> {
    use std::io::Read;
    let mut head = vec![0; magic.len()];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    Some(head == magic)
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect()).unwrap_or_default()
}

fn rpf_nearby(dir: &Path) -> Option<PathBuf> {
    let has_rpf = |d: &Path| files(d).iter().any(|f| ext(f) == "rpf");
    let below = subdirs(dir).into_iter().flat_map(|d| std::iter::once(d.clone()).chain(subdirs(&d)));
    let siblings = dir.parent().map(subdirs).unwrap_or_default().into_iter().filter(|d| d != dir);
    below.chain(siblings).find(|d| has_rpf(d))
}

pub fn in_onedrive(dir: &Path) -> bool {
    let lower = dir.to_string_lossy().to_lowercase();
    ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
        .iter()
        .filter_map(std::env::var_os)
        .any(|v| !v.is_empty() && lower.starts_with(&v.to_string_lossy().to_lowercase()))
        || dir.components().any(|c| c.as_os_str().to_string_lossy().to_lowercase().starts_with("onedrive"))
}

#[cfg(windows)]
fn cloud_only(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x40000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
    std::fs::symlink_metadata(path)
        .map(|m| m.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0)
        .unwrap_or(false)
}

#[cfg(not(windows))]
fn cloud_only(_: &Path) -> bool {
    false
}

pub fn check(dir: &Path) -> Vec<Issue> {
    let mut issues = Vec::new();
    let mut push = |blocking, text: String| issues.push(Issue { blocking, text });
    if !is_game_dir(dir) {
        push(true, tr!("A pasta do jogo não tem o game_scarlett_master.exe."));
        return issues;
    }
    let missing: Vec<&str> = REQUIRED.iter().copied().filter(|f| !dir.join(f).is_file()).collect();
    let missing_rpf = missing.iter().any(|f| f.ends_with(".rpf"));
    if !missing.is_empty() {
        push(true, tr!("Faltam arquivos na pasta do jogo: {files}.", files = missing.join(", ")));
    }
    for dll in REQUIRED.iter().filter(|f| f.ends_with(".dll")) {
        if starts_with(&dir.join(dll), b"MZ") == Some(false) {
            push(true, tr!("{dll} está estragado (comum depois do antivírus). Restaure o arquivo original.", dll = dll));
        }
    }
    if starts_with(&dir.join("data.rpf"), b"9FPR") == Some(true) && starts_with(&dir.join("appdata0.rpf"), b"9FPR") != Some(true) {
        push(true, tr!("O appdata0.rpf está faltando ou com cabeçalho diferente do data.rpf. O jogo fecha ao abrir."));
    }
    if missing_rpf {
        let here = files(dir);
        if here.iter().any(|f| PARTIAL.contains(&ext(f).as_str())) {
            push(true, tr!("Há um download pela metade na pasta do jogo. Termine o download."));
        } else if here.iter().any(|f| ARCHIVES.contains(&ext(f).as_str())) {
            push(true, tr!("Há um arquivo compactado na pasta do jogo. Extraia aqui."));
        } else if let Some(other) = rpf_nearby(dir) {
            push(true, tr!("Os .rpf estão em {path}. Mova os .rpf ou escolha a outra pasta.", path = other.display()));
        }
    }
    if in_onedrive(dir) {
        push(false, tr!("A pasta do jogo está dentro do OneDrive. Isso costuma dar problema; prefira outra pasta."));
    }
    let cloud = files(dir).iter().filter(|f| ext(f) == "rpf" && cloud_only(f)).count();
    if cloud > 0 {
        push(true, tr!("{cloud} arquivo(s) .rpf estão só na nuvem. Marque \"Manter sempre neste dispositivo\".", cloud = cloud));
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("game_scarlett_master.exe"), b"MZ").unwrap();
    }

    #[test]
    fn choose_finds_game_above_and_below() {
        let root = tempfile::tempdir().unwrap();
        let g = root.path().join("Jogo");
        game(&g);
        assert_eq!(choose(root.path()).dir.as_deref(), Some(g.to_str().unwrap()));
        let port = g.join("vodka").join("bin");
        std::fs::create_dir_all(&port).unwrap();
        let c = choose(&port);
        assert_eq!(c.dir.as_deref(), Some(g.to_str().unwrap()));
        assert!(c.message.is_some());
        let src = root.path().join("src");
        std::fs::create_dir_all(src.join("crates")).unwrap();
        std::fs::write(src.join("Cargo.toml"), "").unwrap();
        assert_eq!(choose(&src).dir, None);
    }

    const CONFIG: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<Game configVersion="1">
  <Identity Name="Example.Game" Publisher="CN=Example" Version="1.0.2.1" />
  <ShellVisuals DefaultDisplayName="O Jogo" PublisherDisplayName="Example" />
  <ExecutableList>
    <Executable Name="game_scarlett_master.exe" Id="Game" />
  </ExecutableList>
</Game>"#;

    #[test]
    fn reads_microsoft_game_config_and_finds_every_copy() {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("Jogos").join("Jogo.v1.0.2.1");
        game(&a);
        std::fs::write(a.join("MicrosoftGame.config"), CONFIG).unwrap();
        let b = root.path().join("Backup").join("old").join("Jogo");
        game(&b);
        std::fs::write(b.join("MicrosoftGame.config"), CONFIG.replace("1.0.2.1", "1.0.1.0")).unwrap();
        let wrong = root.path().join("Other").join("Game");
        std::fs::create_dir_all(&wrong).unwrap();
        std::fs::write(wrong.join("MicrosoftGame.config"), CONFIG.replace("game_scarlett_master.exe", "other.exe")).unwrap();
        std::fs::write(wrong.join("game_scarlett_master.exe"), b"MZ").unwrap();
        let too_deep = root.path().join("a").join("b").join("c").join("d");
        game(&too_deep);

        let info = copy_info(&a).unwrap();
        assert_eq!(info.version.as_deref(), Some("1.0.2.1"));
        assert_eq!(info.title.as_deref(), Some("O Jogo"));
        assert!(copy_info(&wrong).is_none(), "the config must list our exe");
        let found = detect_in(&[root.path().to_path_buf()], std::time::Duration::from_secs(10));
        let versions: Vec<_> = found.iter().map(|c| c.version.clone().unwrap_or_default()).collect();
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(versions.contains(&"1.0.1.0".to_string()) && versions.contains(&"1.0.2.1".to_string()));
        assert!(detect_in(&[root.path().to_path_buf()], std::time::Duration::ZERO).is_empty());
        let legacy = root.path().join("legacy");
        game(&legacy);
        assert_eq!(copy_info(&legacy).unwrap().version, None, "a copy without the config still counts");
    }

    #[test]
    fn check_reports_missing_and_broken_files() {
        let root = tempfile::tempdir().unwrap();
        let g = root.path().join("g");
        game(&g);
        for f in REQUIRED {
            std::fs::write(g.join(f), b"MZxx").unwrap();
        }
        std::fs::write(g.join("data.rpf"), b"9FPR....").unwrap();
        std::fs::write(g.join("appdata0.rpf"), b"9FPR....").unwrap();
        assert!(check(&g).iter().all(|i| !i.blocking), "{:?}", check(&g));
        std::fs::write(g.join("Bink2Scarlett.dll"), [0u8; 8]).unwrap();
        std::fs::remove_file(g.join("script.rpf")).unwrap();
        std::fs::write(g.join("dump.part"), b"").unwrap();
        std::fs::remove_file(g.join("appdata0.rpf")).unwrap();
        let texts: Vec<String> = check(&g).into_iter().map(|i| i.text).collect();
        assert!(texts.iter().any(|t| t.contains("script.rpf")));
        assert!(texts.iter().any(|t| t.contains("Bink2Scarlett.dll")));
        assert!(texts.iter().any(|t| t.contains("pela metade")));
        assert!(texts.iter().any(|t| t.contains("appdata0")));
    }
}
