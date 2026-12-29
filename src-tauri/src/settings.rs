use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

use crate::portwatch::Vendor;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Install {
    pub tag: String,
    pub exe: String,
    pub asset: String,
    pub size: u64,
    pub sha256: Option<String>,
    pub variant: String,
    #[serde(default)]
    pub previous: Option<String>,
    pub installed_at: u64,
    /// Hash of the port's exe right after install, checked before each launch.
    #[serde(default)]
    pub exe_sha256: Option<String>,
    /// The version kept on disk by the last update (`<port>.old` or `<exe>.bak`), for going back without a download.
    #[serde(default)]
    pub before: Option<Box<Install>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModInstall {
    pub tag: String,
    pub file: String,
    pub sha256: Option<String>,
    /// Switched off: the file sits as `<file>.off`.
    #[serde(default)]
    pub off: bool,
    /// The other files of a mod installed from a zip on this PC.
    #[serde(default)]
    pub extra: Vec<String>,
    /// Set on a mod installed from a file on this PC: the name it is shown with. No updates.
    #[serde(default)]
    pub from_pc: Option<String>,
    /// SHA-256 of each settings file as installed, so one the person changed is kept on update.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub configs: BTreeMap<String, String>,
}

impl ModInstall {
    /// Every file this mod wrote, relative to the game folder.
    pub fn files(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.file).chain(&self.extra)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub game_dir: Option<String>,
    pub vendor: Option<Vendor>,
    pub selected: Option<String>,
    pub installs: BTreeMap<String, BTreeMap<String, Install>>,
    pub pinned: BTreeMap<String, String>,
    pub last_seen_version: Option<String>,
    pub read_news: Vec<String>,
    pub mods: BTreeMap<String, BTreeMap<String, ModInstall>>,
    pub discord: Option<bool>,
    /// "pt", "en" or "es"; `None` follows Windows.
    pub language: Option<String>,
    pub backup_keep: Option<u32>,
    pub wizard_done: bool,
    /// Launch options chosen per port: port id, then option key, then value.
    pub options: BTreeMap<String, BTreeMap<String, String>>,
    /// Installed ports update by themselves on open and on each refresh (`None`: on).
    pub auto_update: Option<bool>,
    /// Using the launcher with a game controller (`None`: on).
    pub gamepad: Option<bool>,
    /// Ports the person follows: a new version of each is announced.
    pub following: Vec<String>,
    /// Newest version seen of each followed port, to tell when another one comes out.
    pub seen_tags: BTreeMap<String, String>,
    /// Ports that changed version whose notes the person has not opened or dismissed yet.
    pub update_notes: BTreeMap<String, UpdateNotes>,
    /// Mod profiles: game folder, then port id.
    pub profiles: BTreeMap<String, BTreeMap<String, crate::profiles::Profiles>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UpdateNotes {
    pub tag: String,
    pub notes: String,
}

pub fn game_key(dir: &str) -> String {
    dir.trim_end_matches(['\\', '/']).to_lowercase()
}

impl Settings {
    /// An unreadable file is renamed aside (never overwritten), so the user can still recover it.
    pub fn load(path: &Path) -> Settings {
        let Ok(bytes) = std::fs::read(path) else { return Settings::default() };
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            let _ = std::fs::rename(path, path.with_extension(format!("ilegivel-{}.json", crate::config::now())));
            Settings::default()
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let body = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        crate::cache::atomic_write(path, &body).map_err(|e| tr!("Não foi possível salvar as preferências: {error}", error = e))
    }

    pub fn install(&self, port: &str) -> Option<&Install> {
        self.installs.get(&game_key(self.game_dir.as_deref()?))?.get(port)
    }

    pub fn mods_here(&self) -> BTreeMap<String, ModInstall> {
        self.game_dir.as_deref().and_then(|d| self.mods.get(&game_key(d))).cloned().unwrap_or_default()
    }

    /// The mod profiles of a port in this game folder.
    pub fn profiles_here(&self, port: &str) -> crate::profiles::Profiles {
        self.game_dir.as_deref().and_then(|d| self.profiles.get(&game_key(d))?.get(port)).cloned().unwrap_or_default()
    }

    /// The mods the launcher installed in this port, by id.
    pub fn port_mods_here(&self, port: &str) -> crate::profiles::Installed {
        let prefix = format!("{port}/");
        self.mods_here().into_iter().filter_map(|(k, v)| Some((k.strip_prefix(&prefix)?.to_string(), v))).collect()
    }

    pub fn record_profiles(&mut self, port: &str, profiles: crate::profiles::Profiles) {
        let Some(dir) = self.game_dir.as_deref().map(game_key) else { return };
        self.profiles.entry(dir).or_default().insert(port.into(), profiles);
    }

    pub fn record_mod(&mut self, key: String, install: Option<ModInstall>) {
        let Some(dir) = self.game_dir.as_deref().map(game_key) else { return };
        let mods = self.mods.entry(dir).or_default();
        match install {
            Some(i) => mods.insert(key, i),
            None => mods.remove(&key),
        };
    }

    /// Notes the newest version of each followed port and returns the ones that changed since the
    /// last look. The first look only notes it: following a port never announces what is already out.
    pub fn note_tags(&mut self, found: Vec<(String, String)>) -> Vec<(String, String)> {
        found
            .into_iter()
            .filter(|(id, tag)| self.following.contains(id) && self.seen_tags.insert(id.clone(), tag.clone()).is_some_and(|old| &old != tag))
            .collect()
    }

    /// After an uninstall: the install record and the mods of this game folder go, with the pinned
    /// version and the chosen options; following the port stays.
    pub fn forget_install(&mut self, port: &str) {
        if let Some(dir) = self.game_dir.as_deref().map(game_key) {
            if let Some(installs) = self.installs.get_mut(&dir) {
                installs.remove(port);
            }
            if let Some(mods) = self.mods.get_mut(&dir) {
                mods.retain(|k, _| !k.starts_with(&format!("{port}/")));
            }
            // The profiles stay for a reinstall (mods gone are said when applied); none is in use.
            if let Some(p) = self.profiles.get_mut(&dir).and_then(|p| p.get_mut(port)) {
                p.active = None;
            }
        }
        self.pinned.remove(port);
        self.options.remove(port);
        self.update_notes.remove(port);
    }

    /// Call before `record`: keeps the notes to show when an installed port changes version.
    pub fn note_update(&mut self, port: &str, new: &Install, notes: Option<String>) {
        if self.install(port).is_none_or(|old| old.tag == new.tag) {
            return;
        }
        match notes.filter(|n| !n.trim().is_empty()) {
            Some(notes) => {
                let notes = notes.chars().take(20_000).collect();
                self.update_notes.insert(port.into(), UpdateNotes { tag: new.tag.clone(), notes });
            }
            None => {
                self.update_notes.remove(port);
            }
        }
    }

    pub fn record(&mut self, port: &str, install: Install) {
        let Some(dir) = self.game_dir.as_deref().map(game_key) else { return };
        self.installs.entry(dir).or_default().insert(port.into(), install);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_per_game_dir() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut s = Settings { game_dir: Some("E:\\Game\\".into()), ..Default::default() };
        let install = Install {
            tag: "v1".into(),
            exe: "p\\p.exe".into(),
            asset: "p.zip".into(),
            size: 1,
            sha256: None,
            variant: "any".into(),
            previous: None,
            installed_at: 0,
            exe_sha256: None,
            before: None,
        };
        s.record("p", install.clone());
        s.save(&path).unwrap();
        let mut loaded = Settings::load(&path);
        assert_eq!(loaded.install("p"), Some(&install));
        loaded.game_dir = Some("E:\\Other".into());
        assert_eq!(loaded.install("p"), None);
        loaded.game_dir = Some("e:\\game".into());
        assert!(loaded.install("p").is_some());
        assert!(Settings::load(&dir.path().join("missing.json")).game_dir.is_none());
        assert!(!dir.path().join("settings.tmp").exists(), "saved through a temp file and a rename");
    }

    #[test]
    fn a_followed_port_is_announced_only_when_its_version_changes() {
        let mut s = Settings { following: vec!["a".into(), "b".into()], ..Default::default() };
        let found = |a: &str, b: &str| vec![("a".to_string(), a.to_string()), ("b".to_string(), b.to_string())];
        assert!(s.note_tags(found("v1", "v1")).is_empty(), "the first look only notes the versions");
        assert!(s.note_tags(found("v1", "v1")).is_empty());
        assert_eq!(s.note_tags(found("v2", "v1")), vec![("a".to_string(), "v2".to_string())]);
        assert!(s.note_tags(found("v2", "v1")).is_empty(), "announced once");
        s.following.retain(|id| id != "b");
        assert!(s.note_tags(vec![("b".into(), "v9".into())]).is_empty(), "a port no longer followed is not announced");
        assert_eq!(s.seen_tags.get("b").map(String::as_str), Some("v1"), "nor noted");
    }

    #[test]
    fn uninstall_forgets_the_port_here_and_keeps_following_it() {
        let mut s = Settings { game_dir: Some("E:\\Game".into()), following: vec!["p".into()], ..Default::default() };
        let install = Install { tag: "v1".into(), exe: "p\\p.exe".into(), asset: "p.zip".into(), size: 1, sha256: None, variant: "any".into(), previous: None, installed_at: 0, exe_sha256: None, before: None };
        s.record("p", install.clone());
        s.record("q", install);
        let m = ModInstall { tag: "v1".into(), file: "p\\mods\\a.asi".into(), sha256: None, off: false, extra: vec![], from_pc: None, configs: Default::default() };
        s.record_mod("p/a".into(), Some(m.clone()));
        s.record_mod("pq/a".into(), Some(m));
        s.pinned.insert("p".into(), "v1".into());
        s.options.insert("p".into(), [("k".to_string(), "v".to_string())].into());
        s.seen_tags.insert("p".into(), "v1".into());
        let mut profiles = crate::profiles::Profiles::default();
        profiles.save("x", &s.port_mods_here("p"), false).unwrap();
        s.record_profiles("p", profiles);
        s.forget_install("p");
        assert_eq!((s.profiles_here("p").list.len(), s.profiles_here("p").active), (1, None));
        assert!(serde_json::from_str::<Settings>("{}").unwrap().profiles.is_empty());
        assert!(s.install("p").is_none() && s.install("q").is_some());
        assert_eq!(s.mods_here().keys().collect::<Vec<_>>(), ["pq/a"], "only this port's mods");
        assert!(s.pinned.is_empty() && s.options.is_empty());
        assert_eq!((s.following.as_slice(), s.seen_tags.len()), (["p".to_string()].as_slice(), 1));
    }

    #[test]
    fn notes_are_kept_only_when_an_installed_port_changes_version() {
        let mut s = Settings { game_dir: Some("E:\\Game".into()), ..Default::default() };
        let at = |tag: &str| Install { tag: tag.into(), exe: "p\\p.exe".into(), asset: "p.zip".into(), size: 1, sha256: None, variant: "any".into(), previous: None, installed_at: 0, exe_sha256: None, before: None };
        s.note_update("p", &at("v1"), Some("first".into()));
        assert!(s.update_notes.is_empty(), "a new install announces nothing");
        s.record("p", at("v1"));
        s.note_update("p", &at("v1"), Some("same".into()));
        assert!(s.update_notes.is_empty(), "a repair announces nothing");
        s.note_update("p", &at("v2"), Some("changes".into()));
        assert_eq!(s.update_notes.get("p"), Some(&UpdateNotes { tag: "v2".into(), notes: "changes".into() }));
        s.record("p", at("v2"));
        s.note_update("p", &at("v3"), None);
        assert!(s.update_notes.is_empty(), "a version without notes drops the old ones");
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert!(old.update_notes.is_empty());
    }

    #[test]
    fn unreadable_file_is_put_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, b"{ broken").unwrap();
        assert!(Settings::load(&path).game_dir.is_none());
        assert!(!path.exists());
        let aside: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(aside.iter().any(|n| n.starts_with("settings.ilegivel-")), "{aside:?}");
    }
}
