//! Named sets of which of the mods the launcher installed for a port are on. A profile never adds
//! or deletes a mod; applying one only renames files with and without `.off`.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::settings::ModInstall;

const MAX_PROFILES: usize = 30;
const MAX_NAME: usize = 40;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub name: String,
    /// Mod id, then whether it was on. A mod installed later is not here.
    pub mods: BTreeMap<String, bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Profiles {
    pub list: Vec<Profile>,
    /// The one saved or applied last.
    pub active: Option<String>,
}

/// The mods of one port, by id (without the `<port>/` of the settings key).
pub type Installed = BTreeMap<String, ModInstall>;

fn clean_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(tr!("Dê um nome ao perfil."));
    }
    if name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(tr!("O nome do perfil pode ter até {max} letras, sem caracteres de controle.", max = MAX_NAME));
    }
    Ok(name.to_string())
}

impl Profiles {
    fn position(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        self.list.iter().position(|p| p.name.to_lowercase() == name)
    }

    pub fn get(&self, name: &str) -> Result<&Profile, String> {
        self.position(name).map(|i| &self.list[i]).ok_or_else(|| tr!("Esse perfil não existe mais."))
    }

    /// Saves what is on now. `replace` writes over the profile of that name; without it a name in use is refused.
    pub fn save(&mut self, name: &str, installed: &Installed, replace: bool) -> Result<(), String> {
        let name = clean_name(name)?;
        let profile = Profile { name: name.clone(), mods: installed.iter().map(|(id, m)| (id.clone(), !m.off)).collect() };
        match self.position(&name) {
            Some(i) if replace => self.list[i] = profile,
            Some(_) => return Err(tr!("Já existe um perfil chamado {name}.", name = name)),
            None if self.list.len() >= MAX_PROFILES => return Err(tr!("São até {max} perfis por port. Apague um antes.", max = MAX_PROFILES)),
            None => self.list.push(profile),
        }
        self.active = Some(name);
        Ok(())
    }

    pub fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        let to = clean_name(to)?;
        let i = self.position(from).ok_or_else(|| tr!("Esse perfil não existe mais."))?;
        if self.position(&to).is_some_and(|j| j != i) {
            return Err(tr!("Já existe um perfil chamado {name}.", name = to));
        }
        if self.active.as_deref() == Some(self.list[i].name.as_str()) {
            self.active = Some(to.clone());
        }
        self.list[i].name = to;
        Ok(())
    }

    pub fn delete(&mut self, name: &str) -> Result<(), String> {
        let i = self.position(name).ok_or_else(|| tr!("Esse perfil não existe mais."))?;
        let gone = self.list.remove(i);
        if self.active.as_deref() == Some(gone.name.as_str()) {
            self.active = None;
        }
        Ok(())
    }

    /// The profile in use no longer matches what is on.
    pub fn altered(&self, installed: &Installed) -> bool {
        let Some(p) = self.active.as_deref().and_then(|n| self.get(n).ok()) else { return false };
        installed.iter().any(|(id, m)| !m.off != p.mods.get(id).copied().unwrap_or(false))
    }
}

fn on_disk(game: &Path, file: &str) -> bool {
    game.join(file).is_file() || game.join(format!("{file}{}", crate::mods::OFF)).is_file()
}

/// The mod's files to switch: all of them, but a config the person deleted is not missed.
pub fn there<'a>(game: &'a Path, m: &'a ModInstall) -> impl Iterator<Item = &'a String> {
    m.files().filter(|f| !m.configs.keys().any(|c| c.eq_ignore_ascii_case(f)) || on_disk(game, f))
}

/// Every file the port loads is there, switched on or off.
fn present(game: &Path, m: &ModInstall) -> bool {
    there(game, m).all(|f| on_disk(game, f))
}

/// Ids in the profile that are gone (not installed, or their files are), and installed ids the
/// profile does not know.
pub fn differences(game: &Path, profile: &Profile, installed: &Installed) -> (Vec<String>, Vec<String>) {
    let missing = profile.mods.keys().filter(|id| !installed.get(*id).is_some_and(|m| present(game, m))).cloned().collect();
    let fresh = installed.keys().filter(|id| !profile.mods.contains_key(*id)).cloned().collect();
    (missing, fresh)
}

/// Switches the mods to the profile: all of it or nothing. `commit` stores the new on/off state; if
/// it fails, the files go back too. Returns the records that changed.
pub fn apply(game: &Path, profile: &Profile, installed: &Installed, commit: impl FnOnce(&Installed) -> Result<(), String>) -> Result<(), String> {
    let mut done: Vec<(&str, bool)> = vec![];
    let mut changed = Installed::new();
    let switched = (|| -> Result<(), String> {
        for (id, m) in installed {
            if !present(game, m) {
                continue;
            }
            let on = profile.mods.get(id).copied().unwrap_or(false);
            for file in there(game, m) {
                // Only what really gets renamed is renamed back.
                let from = if on { game.join(format!("{file}{}", crate::mods::OFF)) } else { game.join(file) };
                let moves = from.exists();
                crate::mods::switch(game, file, on)?;
                if moves {
                    done.push((file, on));
                }
            }
            changed.insert(id.clone(), ModInstall { off: !on, ..m.clone() });
        }
        Ok(())
    })();
    let result = switched.and_then(|()| commit(&changed));
    if result.is_err() {
        for (file, on) in done.into_iter().rev() {
            let _ = crate::mods::switch(game, file, !on);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(file: &str, off: bool) -> ModInstall {
        ModInstall { tag: "v1".into(), file: file.into(), sha256: None, off, extra: vec![], from_pc: None, configs: Default::default() }
    }

    fn installed(mods: &[(&str, bool)]) -> Installed {
        mods.iter().map(|(id, off)| (id.to_string(), record(&format!("{id}.asi"), *off))).collect()
    }

    #[test]
    fn a_config_the_person_deleted_does_not_leave_the_mod_on() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("m")).unwrap();
        std::fs::write(dir.path().join("m/a.asi"), b"a").unwrap();
        let mut m = record("m/a.asi", false);
        m.extra = vec!["m/a.ini".into()];
        m.configs = BTreeMap::from([("m/a.ini".to_string(), String::new())]);
        let installed = Installed::from([("a".to_string(), m)]);
        let profile = Profile { name: "P".into(), mods: BTreeMap::from([("a".to_string(), false)]) };
        assert_eq!(differences(dir.path(), &profile, &installed), (vec![], vec![]));
        apply(dir.path(), &profile, &installed, |changed| { assert!(changed["a"].off); Ok(()) }).unwrap();
        assert!(dir.path().join("m/a.asi.off").is_file() && !dir.path().join("m/a.asi").exists());
    }

    #[test]
    fn save_rename_delete_and_altered() {
        let mut p = Profiles::default();
        let now = installed(&[("a", false), ("b", true)]);
        assert!(p.save("  ", &now, false).is_err());
        assert!(p.save("a\nb", &now, false).is_err());
        assert!(p.save(&"x".repeat(41), &now, false).is_err());
        p.save(" Corrida ", &now, false).unwrap();
        assert_eq!((p.active.as_deref(), p.altered(&now)), (Some("Corrida"), false));
        assert!(p.save("corrida", &now, false).is_err(), "names do not repeat");
        assert!(p.altered(&installed(&[("a", true), ("b", true)])));
        assert!(p.altered(&installed(&[("a", false), ("b", true), ("c", false)])), "a new mod that is on");
        assert!(!p.altered(&installed(&[("a", false)])), "a removed mod that was off changes nothing");
        p.save("Foto", &installed(&[("a", true)]), false).unwrap();
        assert!(p.rename("Foto", "CORRIDA").is_err());
        p.rename("Foto", "foto").unwrap();
        assert_eq!(p.active.as_deref(), Some("foto"));
        p.delete("foto").unwrap();
        assert_eq!((p.active.clone(), p.list.len()), (None, 1));
        assert!(p.delete("foto").is_err() && !p.altered(&now));
        for i in 0..29 {
            p.save(&i.to_string(), &now, false).unwrap();
        }
        assert!(p.save("mais um", &now, false).is_err());
    }

    #[test]
    fn apply_switches_reports_and_undoes_everything_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path();
        std::fs::write(game.join("a.asi"), b"a").unwrap();
        std::fs::write(game.join("b.asi.off"), b"b").unwrap();
        std::fs::write(game.join("new.asi"), b"n").unwrap();
        let now = installed(&[("a", false), ("b", true), ("new", false), ("lost", false)]);
        let profile = Profile { name: "p".into(), mods: [("a", false), ("b", true), ("gone", true), ("lost", true)].map(|(k, v)| (k.to_string(), v)).into() };
        assert_eq!(differences(game, &profile, &now), (vec!["gone".to_string(), "lost".into()], vec!["new".to_string()]));
        let files = || {
            let mut names: Vec<String> = std::fs::read_dir(game).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        };
        assert_eq!(apply(game, &profile, &now, |_| Err("disco cheio".into())), Err("disco cheio".into()));
        assert_eq!(files(), ["a.asi", "b.asi.off", "new.asi"], "a failed save of the preferences undoes the renames");
        // Both forms of the same file: the switch is refused and nothing stays half done.
        std::fs::write(game.join("new.asi.off"), b"other").unwrap();
        assert!(apply(game, &profile, &now, |_| Ok(())).is_err());
        assert_eq!(files(), ["a.asi", "b.asi.off", "new.asi", "new.asi.off"]);
        std::fs::remove_file(game.join("new.asi.off")).unwrap();
        let mut stored = Installed::new();
        apply(game, &profile, &now, |c| {
            stored = c.clone();
            Ok(())
        })
        .unwrap();
        assert_eq!(files(), ["a.asi.off", "b.asi", "new.asi.off"]);
        assert_eq!(stored.iter().map(|(id, m)| (id.as_str(), m.off)).collect::<Vec<_>>(), [("a", true), ("b", false), ("new", true)]);
    }
}
