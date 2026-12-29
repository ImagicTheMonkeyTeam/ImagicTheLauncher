use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::manifest::valid_repo;
use crate::portwatch::clean;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Works {
    pub build: String,
    pub name: String,
    pub yes: u64,
    pub n: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mod {
    pub id: String,
    pub name: String,
    pub repo: String,
    pub url: Option<String>,
    pub categories: Vec<String>,
    pub likes: u64,
    pub stars: u64,
    pub lead: String,
    pub image: Option<String>,
    pub licence: Option<String>,
    pub release: Option<String>,
    pub archived: bool,
    pub works: Vec<Works>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub updated: String,
    pub pick: Option<String>,
    pub mods: Vec<Mod>,
}

const CATEGORIES: &[&str] = &["fun", "other", "launchers", "menus", "multiplayer", "hooks", "fixes", "graphics"];
const IMAGE_HOSTS: &[&str] = &[
    "raw.githubusercontent.com",
    "github.com",
    "user-images.githubusercontent.com",
    "private-user-images.githubusercontent.com",
];

/// Only https images on GitHub's own hosts, so the app never loads pictures from anywhere else.
pub fn safe_image(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    IMAGE_HOSTS.contains(&host) && path.len() < 400 && !url.contains(|c: char| c.is_whitespace() || c == '"' || c == '\'')
}

pub const FORGES: &[&str] = &["github.com", "gitlab.com", "codeberg.org"];

/// A page on one of the forges we accept for mods: GitHub, GitLab or Codeberg.
pub fn forge_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    FORGES.contains(&host) && !path.is_empty() && url.len() < 300 && !url.contains(|c: char| c.is_whitespace() || c.is_control() || "\"'<>\\".contains(c))
}

fn text(v: &Value, key: &str, max: usize) -> String {
    clean(v.get(key).and_then(Value::as_str).unwrap_or(""), max)
}

fn count(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_f64).filter(|n| n.is_finite() && *n > 0.0).map(|n| n as u64).unwrap_or(0)
}

fn parse_mod(v: &Value) -> Option<Mod> {
    let id = text(v, "id", 80);
    let repo = text(v, "repo", 120);
    if id.is_empty() || v.get("hidden").is_some_and(|h| !h.is_null()) {
        return None;
    }
    let forge = v.get("forge").and_then(Value::as_str);
    let url = match forge {
        None => valid_repo(&repo).then(|| format!("https://github.com/{repo}")),
        Some(_) => Some(text(v, "repoUrl", 200)).filter(|u| forge_url(u)),
    };
    let mut categories: Vec<String> = std::iter::once(v.get("category"))
        .flatten()
        .chain(v.get("also").and_then(Value::as_array).into_iter().flatten())
        .filter_map(Value::as_str)
        .filter(|c| CATEGORIES.contains(c))
        .map(String::from)
        .collect();
    categories.dedup();
    let gh = v.get("gh").filter(|g| g.is_object());
    let gh_text = |key: &str, max| gh.map(|g| text(g, key, max)).filter(|s| !s.is_empty());
    let mut works: Vec<Works> = v
        .get("works")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|w| {
            let build = text(w, "build", 80);
            let n = count(w, "n");
            (!build.is_empty() && n > 0).then(|| Works {
                name: Some(text(w, "name", 60)).filter(|s| !s.is_empty()).unwrap_or_else(|| build.clone()),
                build,
                yes: count(w, "yes").min(n),
                n,
            })
        })
        .collect();
    works.sort_by(|a, b| b.n.cmp(&a.n).then(b.yes.cmp(&a.yes)));
    Some(Mod {
        name: Some(text(v, "name", 60)).filter(|s| !s.is_empty()).unwrap_or_else(|| id.clone()),
        id,
        repo,
        url,
        categories,
        likes: count(v, "likes"),
        stars: gh.map(|g| count(g, "stars")).unwrap_or(0),
        lead: gh_text("lead", 400).or_else(|| gh_text("description", 400)).unwrap_or_default(),
        image: gh.and_then(|g| g.get("image")).and_then(Value::as_str).filter(|u| safe_image(u)).map(String::from),
        licence: gh_text("licence", 40),
        release: gh.and_then(|g| g.get("release")).filter(|r| r.is_object()).map(|r| text(r, "tag", 80)).filter(|t| !t.is_empty()),
        archived: gh.and_then(|g| g.get("archived")).and_then(Value::as_bool).unwrap_or(false),
        works,
    })
}

pub fn parse(bytes: &[u8]) -> Option<Catalog> {
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let list = root.as_object()?.get("mods")?.as_array()?;
    let mut mods: Vec<Mod> = list.iter().filter_map(parse_mod).collect();
    mods.sort_by(|a, b| b.likes.cmp(&a.likes).then(b.stars.cmp(&a.stars)));
    Some(Catalog {
        updated: text(&root, "updated", 40),
        pick: root.get("pick").map(|p| text(p, "id", 80)).filter(|s| !s.is_empty()),
        mods,
    })
}

/// A mod our list knows how to install: one .dll/.asi from the author's release, dropped into
/// the port's mods folder.
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub repo: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_id: Option<u64>,
    #[serde(default)]
    pub tag_prefix: String,
    #[serde(default)]
    pub stable_only: bool,
    pub asset: String,
    #[serde(default)]
    pub note: String,
    /// `gitlab.com` or `codeberg.org`; none means GitHub.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}

pub fn single_file(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    (n.ends_with(".dll") || n.ends_with(".asi"))
        && name.len() <= 100
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.{}".contains(c))
}

impl Entry {
    pub fn valid(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= 80
            && valid_repo(&self.repo)
            && single_file(&self.asset)
            && self.host.as_deref().is_none_or(|h| FORGES[1..].contains(&h))
    }

    pub fn as_port(&self) -> crate::manifest::Port {
        let variant = crate::manifest::Variant { asset: self.asset.clone(), required: true };
        crate::manifest::Port {
            id: self.id.clone(),
            name: self.id.clone(),
            repo: self.repo.clone(),
            repo_id: self.repo_id,
            tag_prefix: self.tag_prefix.clone(),
            stable_only: self.stable_only,
            variants: [("any".to_string(), variant)].into(),
            ..Default::default()
        }
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Works,
    Broken,
    Unknown,
}

/// Whether a mod works on one port: the author's word (Lab release `ports`) and the testers' votes.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Compat {
    pub port: String,
    pub author: bool,
    pub yes: u64,
    pub n: u64,
    pub verdict: Verdict,
}

/// Three or more votes with less than half "works" beat the author's word; otherwise the author
/// counts, then two or more votes with at least 75% "works".
pub fn compat(works: &[Works], declared: &[String], port: &str) -> Compat {
    let author = declared.iter().any(|p| p == port);
    let (yes, n) = works.iter().find(|w| w.build == port).map(|w| (w.yes, w.n)).unwrap_or((0, 0));
    let verdict = if n >= 3 && yes * 2 < n {
        Verdict::Broken
    } else if author || (n >= 2 && yes * 4 >= n * 3) {
        Verdict::Works
    } else if n >= 2 && yes * 2 < n {
        Verdict::Broken
    } else {
        Verdict::Unknown
    };
    Compat { port: port.into(), author, yes, n, verdict }
}

/// The ports named by the newest Lab release that names any.
pub fn declared(releases: &[crate::lab::ModRelease]) -> Vec<String> {
    releases.iter().find(|r| !r.ports.is_empty()).map(|r| r.ports.clone()).unwrap_or_default()
}

/// A mod switched off keeps its file with this suffix, so loaders that look for .dll/.asi skip it.
pub const OFF: &str = ".off";

pub fn switch(game: &std::path::Path, file: &str, on: bool) -> Result<(), String> {
    let path = game.join(file);
    let off = game.join(format!("{file}{OFF}"));
    let (from, to) = if on { (off, path) } else { (path, off) };
    if !from.exists() && to.exists() {
        return Ok(());
    }
    // A rename writes over the destination: with both forms there, neither is lost.
    if from.exists() && to.exists() {
        return Err(tr!("Existem {file} e {file}{suffix} na pasta de mods. Apague ou mova um dos dois e tente de novo.", file = file, suffix = OFF));
    }
    std::fs::rename(&from, &to).map_err(|e| crate::install::io_message(&e))
}

/// A file of the mods folder the launcher did not put there.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Foreign {
    /// Without `.off`.
    pub name: String,
    pub size: u64,
    pub off: bool,
}

/// The loadable files (`accept`, or .dll/.asi) of the mods folder that are not the launcher's:
/// `ours` holds their names without `.off`, lowercase. Folders and links are not listed.
pub fn foreign(dir: &std::path::Path, accept: &[String], ours: &std::collections::HashSet<String>) -> Vec<Foreign> {
    let loads = |name: &str| match accept.is_empty() {
        true => name.ends_with(".dll") || name.ends_with(".asi"),
        false => accept.iter().any(|e| name.ends_with(&e.to_ascii_lowercase())),
    };
    let mut out: Vec<Foreign> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let meta = std::fs::symlink_metadata(e.path()).ok().filter(|m| m.is_file() && !crate::install::is_link(m))?;
            let file = e.file_name().into_string().ok()?;
            let off = file.to_ascii_lowercase().ends_with(OFF);
            let name = if off { file[..file.len() - OFF.len()].to_string() } else { file };
            let lower = name.to_ascii_lowercase();
            (loads(&lower) && !ours.contains(&lower) && !crate::sixm_port::ours(&lower)).then_some(Foreign { name, size: meta.len(), off })
        })
        .collect();
    out.sort_by_key(|f| (f.name.to_lowercase(), f.off));
    out
}

/// Where "play without mods" puts the port's mods folder during that one session.
pub fn parked(dir: &std::path::Path) -> std::path::PathBuf {
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    dir.with_file_name(format!("{name}.imagic-sem-mods"))
}

/// Moves the mods folder aside; `false` when there was nothing to move.
pub fn park(dir: &std::path::Path) -> Result<bool, String> {
    if !dir.is_dir() {
        return Ok(false);
    }
    let to = parked(dir);
    // Leftovers of an earlier session (launcher closed mid-game) go back first.
    let _ = unpark(dir);
    if to.exists() {
        return Err(tr!("Alguns mods de uma partida sem mods anterior ainda estão em {from}. Mova o que estiver lá de volta para {to} e tente de novo.", from = to.display(), to = dir.display()));
    }
    crate::install::rename(dir, &to).map(|_| true).map_err(|e| crate::install::io_message(&e))
}

/// Puts the mods back exactly as they were. Whatever the port created meanwhile with the same name
/// stays next to it as `<name>.imagic-conflito-<time>`; nothing is deleted. Goes on after an error
/// (a file in use) and reports the first one; what failed stays parked for the next try.
pub fn unpark(dir: &std::path::Path) -> std::io::Result<()> {
    let from = parked(dir);
    if !from.is_dir() {
        return Ok(());
    }
    // A plain rename, no waiting: this runs when a session ends (the screen polls it), and what
    // fails stays parked for the next start or the next "play without mods".
    if !dir.exists() {
        return std::fs::rename(&from, dir);
    }
    let result = merge(&from, dir, crate::config::now());
    let _ = std::fs::remove_dir(&from);
    result
}

fn same_as_a_kept_conflict(file: &std::path::Path, dir: &std::path::Path, name: &str) -> bool {
    let prefix = format!("{name}.imagic-conflito-");
    let Ok(mine) = crate::install::sha256_file(file) else { return false };
    std::fs::read_dir(dir).map(|r| r.flatten().any(|e| e.file_name().to_string_lossy().starts_with(&prefix) && crate::install::sha256_file(&e.path()).is_ok_and(|h| h == mine))).unwrap_or(false)
}

fn merge(from: &std::path::Path, to: &std::path::Path, now: u64) -> std::io::Result<()> {
    let mut first = Ok(());
    for entry in std::fs::read_dir(from)?.flatten() {
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        let moved = if src.is_dir() && dst.is_dir() {
            merge(&src, &dst, now).and_then(|_| std::fs::remove_dir(&src))
        } else {
            let name = entry.file_name().to_string_lossy().into_owned();
            let aside = to.join(format!("{name}.imagic-conflito-{now}"));
            // The port writes the same file every session: one kept copy of it is enough.
            // Earlier copies sit with the parked files during the session, or already back.
            let kept = dst.is_file() && [to, from].iter().any(|d| same_as_a_kept_conflict(&dst, d, &name));
            let cleared = match (dst.exists(), kept) {
                (false, _) => Ok(()),
                (true, true) => std::fs::remove_file(&dst),
                (true, false) => std::fs::rename(&dst, &aside),
            };
            cleared.and_then(|_| std::fs::rename(&src, &dst))
        };
        if first.is_ok() {
            first = moved;
        }
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/mods.json");

    #[test]
    fn unpark_merges_subfolders_and_play_without_mods_works_again() {
        let root = tempfile::tempdir().unwrap();
        let mods = root.path().join("mods");
        std::fs::create_dir_all(mods.join("ViceHook")).unwrap();
        std::fs::write(mods.join("ViceHook").join("cfg.ini"), b"mine").unwrap();
        std::fs::write(mods.join("a.asi"), b"a").unwrap();
        assert!(park(&mods).unwrap());
        std::fs::create_dir_all(mods.join("ViceHook")).unwrap();
        std::fs::write(mods.join("a.asi"), b"port").unwrap();
        unpark(&mods).unwrap();
        assert_eq!(std::fs::read(mods.join("ViceHook").join("cfg.ini")).unwrap(), b"mine", "the user's file is back in place");
        assert_eq!(std::fs::read(mods.join("a.asi")).unwrap(), b"a");
        let aside: Vec<_> = std::fs::read_dir(&mods).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("a.asi.imagic-conflito-")).collect();
        assert_eq!(aside.len(), 1, "what the port made meanwhile is kept aside");
        assert!(!parked(&mods).exists());
        assert!(park(&mods).unwrap(), "play without mods works again");
        std::fs::create_dir_all(parked(&mods).join("x")).unwrap();
        unpark(&mods).unwrap();
        assert!(mods.join("ViceHook").join("cfg.ini").is_file());
    }

    #[test]
    fn compat_weighs_author_and_votes() {
        let w = |yes, n| vec![Works { build: "vodka".into(), name: "VODKA".into(), yes, n }];
        let author = ["vodka".to_string()];
        assert_eq!(compat(&w(0, 0), &author, "vodka").verdict, Verdict::Works);
        assert_eq!(compat(&w(3, 4), &[], "vodka").verdict, Verdict::Works);
        assert_eq!(compat(&w(2, 4), &[], "vodka").verdict, Verdict::Unknown);
        assert_eq!(compat(&w(0, 2), &[], "vodka").verdict, Verdict::Broken);
        assert_eq!(compat(&w(1, 1), &[], "vodka").verdict, Verdict::Unknown, "one vote is not enough");
        assert_eq!(compat(&w(1, 5), &author, "vodka").verdict, Verdict::Broken, "many broken votes beat the author");
        assert_eq!(compat(&w(0, 2), &author, "vodka").verdict, Verdict::Works);
        let other = compat(&w(9, 9), &author, "cnf");
        assert_eq!((other.author, other.n, other.verdict), (false, 0, Verdict::Unknown));
        let r = |ports: &[&str]| crate::lab::ModRelease { version: "1".into(), channel: "release".into(), published: None, url: None, ports: ports.iter().map(|s| s.to_string()).collect(), changelog: "".into() };
        assert_eq!(declared(&[r(&[]), r(&["vodka", "cnf"]), r(&["x"])]), ["vodka", "cnf"]);
        assert!(declared(&[]).is_empty());
    }

    #[test]
    fn switch_renames_and_is_idempotent() {
        let game = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(game.path().join("p/mods")).unwrap();
        std::fs::write(game.path().join("p/mods/a.asi"), b"x").unwrap();
        switch(game.path(), "p/mods/a.asi", false).unwrap();
        assert!(!game.path().join("p/mods/a.asi").exists() && game.path().join("p/mods/a.asi.off").exists());
        switch(game.path(), "p/mods/a.asi", false).unwrap();
        switch(game.path(), "p/mods/a.asi", true).unwrap();
        assert_eq!(std::fs::read(game.path().join("p/mods/a.asi")).unwrap(), b"x");
        assert!(switch(game.path(), "p/mods/gone.asi", true).is_err());
    }

    #[test]
    fn the_same_file_recreated_every_session_leaves_one_conflict_copy() {
        let root = tempfile::tempdir().unwrap();
        let mods = root.path().join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("loader.ini"), b"mine").unwrap();
        for _ in 0..3 {
            assert!(park(&mods).unwrap());
            std::fs::create_dir_all(&mods).unwrap();
            std::fs::write(mods.join("loader.ini"), b"port default").unwrap();
            unpark(&mods).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(1100));
        }
        let conflicts: Vec<_> = std::fs::read_dir(&mods).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains("imagic-conflito")).collect();
        assert_eq!(conflicts.len(), 1, "one copy of what the port wrote, not one per session");
        assert_eq!(std::fs::read(mods.join("loader.ini")).unwrap(), b"mine");
    }

    #[test]
    fn foreign_files_leave_out_ours_and_the_6m() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["mine.asi", "Old.DLL.off", "Launcher.asi", "conf.ini", "sixm.dll", "sixm_host.dll", "a.asi.imagic-antes"] {
            std::fs::write(dir.path().join(f), b"ab").unwrap();
        }
        std::fs::create_dir(dir.path().join("sub.dll")).unwrap();
        let ours = ["launcher.asi".to_string()].into();
        let got: Vec<(String, bool)> = foreign(dir.path(), &[], &ours).into_iter().map(|f| (f.name, f.off)).collect();
        assert_eq!(got, [("mine.asi".to_string(), false), ("Old.DLL".into(), true)]);
        assert_eq!(foreign(dir.path(), &[".asi".into()], &ours).len(), 1);
        // With both forms there, neither is written over.
        std::fs::write(dir.path().join("mine.asi.off"), b"other").unwrap();
        assert!(switch(dir.path(), "mine.asi", false).is_err() && switch(dir.path(), "mine.asi", true).is_err());
        assert_eq!(std::fs::read(dir.path().join("mine.asi.off")).unwrap(), b"other");
    }

    #[test]
    fn park_and_unpark_keep_every_file() {
        let root = tempfile::tempdir().unwrap();
        let mods = root.path().join("mods");
        assert!(!park(&mods).unwrap(), "no folder, nothing parked");
        std::fs::create_dir_all(mods.join("sub")).unwrap();
        std::fs::write(mods.join("a.asi"), b"a").unwrap();
        std::fs::write(mods.join("b.asi"), b"old").unwrap();
        assert!(park(&mods).unwrap());
        assert!(!mods.exists() && parked(&mods).join("a.asi").is_file());
        // The port recreated the folder and wrote its own b.asi during the session.
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("b.asi"), b"new").unwrap();
        unpark(&mods).unwrap();
        assert_eq!(std::fs::read(mods.join("a.asi")).unwrap(), b"a");
        assert!(mods.join("sub").is_dir());
        assert_eq!(std::fs::read(mods.join("b.asi")).unwrap(), b"old", "the user's mod is back");
        assert!(!parked(&mods).exists());
        assert!(park(&mods).unwrap());
        unpark(&mods).unwrap();
        assert!(mods.join("a.asi").is_file() && !parked(&mods).exists());
        unpark(&mods).unwrap();
    }

    #[test]
    fn parses_saved_fixture() {
        let c = parse(FIXTURE).expect("fixture parses");
        assert!(c.mods.len() > 200, "{}", c.mods.len());
        assert!(c.pick.is_some() && !c.updated.is_empty());
        assert!(c.mods.windows(2).all(|w| w[0].likes >= w[1].likes));
        assert!(c.mods.iter().all(|m| m.image.as_deref().is_none_or(safe_image)));
        assert!(c.mods.iter().all(|m| m.lead.chars().count() <= 400));
        assert!(c.mods.iter().all(|m| m.categories.iter().all(|k| CATEGORIES.contains(&k.as_str()))));
        let ach = c.mods.iter().find(|m| m.id == "gta-vi-achievements").unwrap();
        assert_eq!(ach.url.as_deref(), Some("https://github.com/Sumo1433/SumoNoir-Achievements"));
        assert_eq!(ach.works[0].build, "vodka");
        let codeberg = c.mods.iter().find(|m| m.repo == "RavenLorr/causeway-bank").unwrap();
        assert_eq!(codeberg.url.as_deref(), Some("https://codeberg.org/RavenLorr/causeway-bank"));
        assert_eq!(codeberg.image, None, "images outside GitHub are dropped");
        let codefloe = c.mods.iter().find(|m| m.id == "drivelab").unwrap();
        assert_eq!(codefloe.url, None, "only GitHub, GitLab and Codeberg pages");
        assert!(forge_url("https://gitlab.com/a/b") && !forge_url("https://gitlab.com") && !forge_url("http://github.com/a"));
    }

    #[test]
    fn rejects_wrong_shape_and_hides_gone_mods() {
        assert!(parse(b"[]").is_none());
        assert!(parse(br#"{"mods":{}}"#).is_none());
        let raw = br#"{"mods":[
            {"id":"a","name":"A","repo":"x/a","category":"fun","also":["menus","bogus"],"likes":3,
             "gh":{"image":"http://raw.githubusercontent.com/x.png","lead":"l","stars":"9","release":{"tag":"v1"}},
             "works":[{"build":"vodka","yes":9,"n":2},{"build":"","n":4}]},
            {"id":"b","repo":"x/b","hidden":"gone"},
            {"id":"c","repo":"javascript:x","gh":{"image":"https://raw.githubusercontent.com/o/r/main/a.png"}}]}"#;
        let c = parse(raw).unwrap();
        assert_eq!(c.mods.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        let a = &c.mods[0];
        assert_eq!(a.categories, ["fun", "menus"]);
        assert_eq!((a.image.as_deref(), a.stars, a.release.as_deref()), (None, 0, Some("v1")));
        assert_eq!(a.works, [Works { build: "vodka".into(), name: "vodka".into(), yes: 2, n: 2 }]);
        assert_eq!(c.mods[1].url, None);
        assert!(c.mods[1].image.is_some());
    }

    #[test]
    fn entries_install_one_file_only() {
        let e = |asset: &str| Entry { id: "m".into(), repo: "a/b".into(), repo_id: None, tag_prefix: "".into(), stable_only: false, asset: asset.into(), note: "".into(), host: None };
        assert!(e("Achievements.dll").valid() && e("Mod-{version}.asi").valid());
        let on = |host: &str| Entry { host: Some(host.into()), ..e("a.asi") };
        assert!(on("gitlab.com").valid() && on("codeberg.org").valid());
        assert!(!on("github.com").valid() && !on("codefloe.com").valid() && !on("evil.example").valid());
        assert!(!e("mod.zip").valid() && !e("../x.dll").valid() && !e("a\\b.dll").valid());
        let port = e("Achievements.dll").as_port();
        let assets: Vec<crate::github::Asset> = serde_json::from_value(serde_json::json!([
            {"name":"SumoNoir-Achievements-3.2.0.zip","browser_download_url":"u1","size":1},
            {"name":"Achievements.dll","browser_download_url":"u2","size":1}
        ]))
        .unwrap();
        let (_, variant) = port.variant(crate::portwatch::Vendor::Unknown).unwrap();
        assert_eq!(crate::github::pick_asset(&assets, variant, "v3.2.0", "").unwrap().name, "Achievements.dll");
    }
}
