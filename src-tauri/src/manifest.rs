use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::portwatch::Vendor;

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub version: u32,
    /// Grows with every published change. A copy older than the one built into the app never replaces it.
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub ports: Vec<Port>,
    #[serde(default)]
    pub blocked: Vec<Blocked>,
    #[serde(default)]
    pub runtimes: BTreeMap<String, crate::runtimes::RuntimeDef>,
    #[serde(default)]
    pub mods: Vec<crate::mods::Entry>,
    /// Remote switch for everything that reads the PortWatch Lab API; `false` hides it all.
    #[serde(default = "yes")]
    pub lab: bool,
    /// Servers pinned at the top of the Servers page.
    #[serde(default)]
    pub featured: Vec<crate::servers::Featured>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Port {
    pub id: String,
    pub name: String,
    pub repo: String,
    /// GitHub's numeric id of the repo: releases are read by it, so a repo recreated under the same
    /// name by someone else (deleted account, name taken) is never the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_id: Option<u64>,
    #[serde(default)]
    pub tag_prefix: String,
    #[serde(default)]
    pub stable_only: bool,
    #[serde(deserialize_with = "known_variants")]
    pub variants: BTreeMap<String, Variant>,
    #[serde(default)]
    pub exe: Vec<String>,
    #[serde(default)]
    pub subdir: String,
    #[serde(default)]
    pub launch: Launch,
    #[serde(default)]
    pub clean_dirs: Vec<String>,
    #[serde(default)]
    pub state: State,
    /// The author's repository is offline: known before anyone clicks. Installed copies keep working.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub down: bool,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub runtimes: Vec<String>,
    #[serde(default)]
    pub runtime_dir: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub winget: Vec<crate::runtimes::Winget>,
    #[serde(default)]
    pub mods_dir: Option<String>,
    /// File kinds the port loads from its mods folder (`[".dll"]`); empty means any mod.
    #[serde(default)]
    pub mods_accept: Vec<String>,
    /// Where the port keeps the saves, in the order it looks (see `saves::valid_template`).
    #[serde(default)]
    pub saves: Vec<String>,
    /// The port's key file, when its format is documented.
    #[serde(default, deserialize_with = "crate::keys::lenient", skip_serializing_if = "Option::is_none")]
    pub keys: Option<crate::keys::Keys>,
    /// Launch options the port's own README or docs document, curated by us.
    #[serde(default, deserialize_with = "lenient")]
    pub options: Vec<LaunchOption>,
    /// Whether 6M opens on this port: `"works"` or `"fails"`; absent (or unknown) means not tested.
    #[serde(default, deserialize_with = "sixm_support", skip_serializing_if = "Option::is_none")]
    pub sixm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sixm_note: Option<String>,
    /// How to prepare the shaders without playing (the port's documented command).
    #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
    pub prepare: Option<crate::shaders::Prepare>,
    /// Shader cache folder the port documents as safe to delete.
    #[serde(default, deserialize_with = "optional", skip_serializing_if = "Option::is_none")]
    pub shader_cache: Option<String>,
}

/// A field this version does not understand is left out alone.
fn optional<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(T::deserialize(serde_json::Value::deserialize(d)?).ok())
}

fn sixm_support<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let raw = serde_json::Value::deserialize(d)?;
    Ok(raw.as_str().filter(|s| ["works", "fails"].contains(s)).map(str::to_string))
}

/// A list where an item this version does not understand (new `kind`, other shape) is dropped alone.
fn lenient<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    let raw = Vec::<serde_json::Value>::deserialize(d)?;
    Ok(raw.into_iter().filter_map(|v| T::deserialize(v).ok()).collect())
}

/// Variants for a card vendor this version does not know (`intel`) are skipped, never the port.
fn known_variants<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, Variant>, D::Error> {
    let raw = BTreeMap::<String, serde_json::Value>::deserialize(d)?;
    Ok(raw
        .into_iter()
        .filter(|(k, _)| ["nvidia", "amd", "any"].contains(&k.as_str()))
        .filter_map(|(k, v)| Some((k, Variant::deserialize(v).ok()?)))
        .collect())
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum OptionKind {
    /// `name value` at the end of the arguments (`--console series-s`).
    Arg,
    /// The chosen value is the argument itself (`--series-x`).
    Flag,
    /// Environment variable `name=value`; the name must carry one of the port's own prefixes.
    Env,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOption {
    pub key: String,
    pub label: String,
    pub kind: OptionKind,
    #[serde(default)]
    pub name: String,
    pub values: Vec<Choice>,
    #[serde(default)]
    pub help: String,
    /// Where the author documents it ("docs/environment-variables.md L55").
    pub source: String,
}

fn token(s: &str, extra: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

impl LaunchOption {
    pub fn valid(&self, prefixes: &[String]) -> bool {
        let flag = |s: &str| s.starts_with("--") && token(s, "-");
        let name_ok = match self.kind {
            OptionKind::Arg => flag(&self.name),
            OptionKind::Flag => self.name.is_empty(),
            OptionKind::Env => token(&self.name, "_") && self.name == self.name.to_ascii_uppercase() && prefixes.iter().any(|p| self.name.starts_with(p.as_str())),
        };
        safe_name(&self.key)
            && name_ok
            && !self.label.is_empty()
            && !self.source.is_empty()
            && !self.values.is_empty()
            && self.values.len() <= 12
            && self.values.iter().all(|c| !c.label.is_empty() && if self.kind == OptionKind::Flag { flag(&c.value) } else { token(&c.value, "._-") })
    }

    /// The value chosen for this option, only if it is one of the listed ones.
    pub fn pick<'a>(&self, chosen: &'a std::collections::BTreeMap<String, String>) -> Option<&'a str> {
        chosen.get(&self.key).map(String::as_str).filter(|v| self.values.iter().any(|c| c.value == *v))
    }
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Variant {
    pub asset: String,
    #[serde(default)]
    pub required: bool,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Launch {
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub env_prefixes: Vec<String>,
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    #[serde(rename = "ok")]
    Ok,
    #[serde(rename = "bloqueado")]
    Blocked,
    #[serde(rename = "sem-release")]
    NoRelease,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Blocked {
    pub id: String,
    #[serde(default)]
    pub reason: String,
}

pub const RUNTIMES: &[&str] = &["agility", "dlss", "streamline", "fsr", "sdl3"];

fn safe_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && s != ".." && s != "."
}

/// An exe path inside the port. The file name may also have inner spaces ("Port Launcher.exe"),
/// never a leading or trailing space or dot; no part may be a Windows device name.
pub(crate) fn safe_exe(path: &str) -> bool {
    let reserved = |part: &str| {
        let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || matches!(stem.as_bytes(), [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9'])
    };
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    let Some((file, dirs)) = parts.split_last() else { return false };
    let file_ok = !file.is_empty()
        && file.len() <= 100
        && file.chars().all(|c| c.is_ascii_alphanumeric() || "-_. ".contains(c))
        && !file.starts_with([' ', '.'])
        && !file.ends_with([' ', '.'])
        && !file.contains("..");
    file_ok && dirs.iter().all(|d| safe_name(d)) && !parts.iter().any(|p| reserved(p))
}

pub fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    matches!((parts.next(), parts.next(), parts.next()), (Some(o), Some(r), None) if safe_name(o) && safe_name(r))
}

pub fn safe_relative(path: &str) -> bool {
    path.is_empty() || path.split(['/', '\\']).all(safe_name)
}

/// A launch argument or variable value: a path only under the port's, the game's or our own folder
/// (`{portDir}\dlss`), never a UNC or absolute path of its own, never `..`.
pub fn safe_launch_value(value: &str) -> bool {
    let rooted = ["{portDir}", "{gameDir}", "{dataDir}", "{gameExe}"].iter().find_map(|p| value.strip_prefix(p));
    let rest = rooted.unwrap_or(value);
    value.len() <= 200
        && !value.chars().any(|c| c.is_control())
        && !rest.contains(['{', '}', ':', '%', '"'])
        && !value.contains("\\\\")
        && !value.contains("//")
        && rest.split(['/', '\\']).all(|c| c != "..")
        && match rooted {
            Some(r) => r.is_empty() || r.starts_with(['/', '\\']),
            None => !rest.starts_with(['/', '\\']),
        }
}

impl Port {
    /// Drops the options, winget packages and runtimes this version does not understand, so a new
    /// kind published in the manifest never takes the whole port away from older launchers.
    fn tidy(mut self) -> Port {
        let prefixes = self.launch.env_prefixes.clone();
        self.options.retain(|o| o.valid(&prefixes));
        self.prepare = self.prepare.take().filter(|p| p.valid(&self.id, &prefixes));
        self.shader_cache = self.shader_cache.take().filter(|t| crate::shaders::valid_cache(t, &prefixes));
        self.winget.retain(crate::runtimes::Winget::valid);
        self.keys = self.keys.filter(|k| k.valid(&prefixes));
        self.runtimes.retain(|r| RUNTIMES.contains(&crate::runtimes::kind(r)));
        // Never the game folder itself: extracting there would write (and clean) among the game's files.
        if self.subdir.is_empty() {
            self.subdir = self.id.clone();
        }
        self
    }

    fn valid(&self) -> bool {
        let own_key = |k: &String| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && self.launch.env_prefixes.iter().any(|p| !p.is_empty() && k.starts_with(p.as_str()));
        safe_name(&self.id)
            && valid_repo(&self.repo)
            && !self.variants.is_empty()
            && self.variants.values().all(|v| !v.asset.is_empty())
            && safe_relative(&self.subdir)
            && self.exe.iter().all(|p| safe_exe(p))
            && self.clean_dirs.iter().all(|p| safe_relative(p) && !p.is_empty())
            && self.runtime_dir.as_deref().is_none_or(safe_relative)
            && self.mods_dir.as_deref().is_none_or(|d| safe_relative(d) && !d.is_empty())
            && self.mods_accept.iter().all(|e| e.starts_with('.') && token(&e[1..], ""))
            && self.saves.iter().all(|t| crate::saves::valid_template(t, &self.launch.env_prefixes))
            && self.launch.env.keys().all(own_key)
            && self.launch.env.values().chain(&self.launch.args).all(|v| safe_launch_value(v))
    }

    pub fn variant(&self, vendor: Vendor) -> Option<(&str, &Variant)> {
        let key = match vendor {
            Vendor::Amd => "amd",
            _ => "nvidia",
        };
        [key, "any", "nvidia", "amd"]
            .into_iter()
            .find_map(|k| self.variants.get_key_value(k))
            .map(|(k, v)| (k.as_str(), v))
    }

    pub fn has_vendor_variants(&self) -> bool {
        self.variants.contains_key("nvidia") && self.variants.contains_key("amd")
    }
}

impl Manifest {
    /// Read item by item: an entry this version does not understand (new enum value, other type) is
    /// dropped alone, so the block list, the Lab switch and the other entries always keep working.
    pub fn parse(bytes: &[u8]) -> Option<Manifest> {
        use serde::de::DeserializeOwned;
        use serde_json::Value;
        let raw: serde_json::Map<String, Value> = serde_json::from_slice(bytes).ok()?;
        (raw.get("version")?.as_u64()? == 1).then_some(())?;
        fn items<T: DeserializeOwned>(raw: &serde_json::Map<String, Value>, key: &str) -> Vec<T> {
            let list = raw.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
            list.iter().filter_map(|v| T::deserialize(v).ok()).collect()
        }
        let blocked = raw.get("blocked").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        Some(Manifest {
            version: 1,
            revision: raw.get("revision").and_then(Value::as_u64).unwrap_or(0),
            ports: items::<Port>(&raw, "ports").into_iter().map(Port::tidy).filter(Port::valid).collect(),
            blocked: blocked
                .iter()
                .filter_map(|b| {
                    let id = b.get("id").and_then(Value::as_str).or(b.as_str())?;
                    Some(Blocked { id: id.into(), reason: b.get("reason").and_then(Value::as_str).unwrap_or_default().into() })
                })
                .collect(),
            runtimes: raw
                .get("runtimes")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .filter(|(name, _)| RUNTIMES.contains(&crate::runtimes::kind(name)))
                .filter_map(|(name, def)| Some((name.clone(), crate::runtimes::RuntimeDef::deserialize(def).ok().filter(|d| d.valid())?)))
                .collect(),
            mods: items::<crate::mods::Entry>(&raw, "mods").into_iter().filter(crate::mods::Entry::valid).collect(),
            // Anything but `true` or a missing key switches the Lab off: the owner's switch must never fail open.
            lab: raw.get("lab").is_none_or(|v| v.as_bool() == Some(true)),
            featured: items::<crate::servers::Featured>(&raw, "featured").into_iter().filter(crate::servers::Featured::valid).collect(),
        })
    }

    pub fn embedded() -> Manifest {
        Manifest::parse(crate::config::EMBEDDED_MANIFEST.as_bytes()).unwrap_or_default()
    }

    /// This (downloaded or cached) copy, unless it is older than the built-in one: then the built-in
    /// one stays, still honouring the copy's block list and Lab switch. `true` when this copy is used.
    pub fn over(self, embedded: Manifest) -> (Manifest, bool) {
        if self.revision >= embedded.revision {
            return (self, true);
        }
        let mut kept = embedded;
        kept.blocked.extend(self.blocked);
        kept.lab &= self.lab;
        (kept, false)
    }

    pub fn blocked(&self, id: &str) -> Option<&Blocked> {
        self.blocked.iter().find(|b| b.id.eq_ignore_ascii_case(id))
    }

    pub fn port(&self, id: &str) -> Option<&Port> {
        self.ports.iter().find(|p| p.id == id)
    }

    pub fn mod_entry(&self, id: &str) -> Option<&crate::mods::Entry> {
        self.mods.iter().find(|m| m.id == id)
    }

    pub fn env_prefixes(&self) -> Vec<String> {
        self.ports.iter().flat_map(|p| p.launch.env_prefixes.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_manifest_is_valid() {
        let raw = crate::config::EMBEDDED_MANIFEST.as_bytes();
        let manifest = Manifest::parse(raw).expect("embedded manifest parses");
        let total = serde_json::from_slice::<serde_json::Value>(raw).unwrap()["ports"].as_array().unwrap().len();
        assert_eq!(manifest.ports.len(), total, "every embedded port passes validation");
        assert!(manifest.port("vodka").is_some());
        assert_eq!(manifest.featured.len(), 1, "the 6BR server is pinned");
        let ports_with = |key: &str| {
            serde_json::from_slice::<serde_json::Value>(raw).unwrap()["ports"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|p| p[key].as_array().is_some_and(|a| !a.is_empty()))
                .count()
        };
        assert_eq!(manifest.ports.iter().filter(|p| !p.saves.is_empty()).count(), ports_with("saves"), "no save folder dropped");
        assert_eq!(manifest.ports.iter().filter(|p| !p.options.is_empty()).count(), ports_with("options"), "no launch options dropped");
        let runtimes = serde_json::from_slice::<serde_json::Value>(raw).unwrap()["runtimes"].as_object().unwrap().len();
        assert_eq!(manifest.runtimes.len(), runtimes, "every embedded runtime passes validation");
        let mods = serde_json::from_slice::<serde_json::Value>(raw).unwrap()["mods"].as_array().unwrap().len();
        assert_eq!(manifest.mods.len(), mods, "every embedded mod passes validation");
    }

    #[test]
    fn sixm_support_is_optional_and_only_known_words_count() {
        let port = |extra: &str| serde_json::from_str::<Port>(&format!(r#"{{"id":"a","name":"A","repo":"o/r","variants":{{}}{extra}}}"#)).unwrap();
        assert_eq!(port("").sixm, None);
        assert_eq!(port(r#","sixm":"works","sixmNote":"ok""#).sixm.as_deref(), Some("works"));
        assert_eq!(port(r#","sixm":"fails""#).sixm.as_deref(), Some("fails"));
        assert_eq!(port(r#","sixm":"maybe""#).sixm, None);
        assert_eq!(port(r#","sixm":true"#).sixm, None);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        // Older launchers read newer manifests: a field they do not know must not break them.
        let m = Manifest::parse(br#"{"version":1,"somethingNew":[1],"ports":[{"id":"ok","name":"A","repo":"a/b","future":true,"variants":{"any":{"asset":"x.zip"}}}]}"#).unwrap();
        assert_eq!(m.ports.len(), 1);
    }

    #[test]
    fn drops_unsafe_entries() {
        let raw = br#"{"version":1,"ports":[
            {"id":"ok","name":"A","repo":"a/b","variants":{"any":{"asset":"x.zip"}}},
            {"id":"bad-repo","name":"B","repo":"https://evil/x","variants":{"any":{"asset":"x.zip"}}},
            {"id":"bad-dir","name":"C","repo":"a/c","subdir":"..\\..\\Windows","variants":{"any":{"asset":"x.zip"}}},
            {"id":"bad-variant","name":"D","repo":"a/d","variants":{"intel":{"asset":"x.zip"}}},
            {"id":"bad-saves","name":"E","repo":"a/e","saves":["C:\\Windows"],"variants":{"any":{"asset":"x.zip"}}}
        ],"blocked":[{"id":"OK","reason":"pedido do autor"}]}"#;
        let m = Manifest::parse(raw).unwrap();
        assert_eq!(m.ports.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["ok"]);
        assert_eq!(m.blocked("ok").unwrap().reason, "pedido do autor");
        assert!(m.blocked("other").is_none());
        assert!(Manifest::parse(br#"{"version":2}"#).is_none());
    }

    #[test]
    fn exe_names_may_have_inner_spaces_only() {
        for ok in ["Port Launcher.exe", "bin/Port Launcher.exe", "bin\\a.exe", "console.exe"] {
            assert!(safe_exe(ok), "{ok}");
        }
        let bad = [
            "", " a.exe", "a.exe ", "a.exe.", ".a.exe", "my bin/a.exe", "bin /a.exe", "bin/", "/a.exe", "../a.exe", "a..exe", "C:\\a.exe", "C:a.exe",
            "CON.exe", "nul .exe", "Com1.exe", "aux/a.exe", "a\t.exe", "a\n.exe", "a\"b.exe", "a&b.exe", "a%b.exe",
        ];
        for bad in bad {
            assert!(!safe_exe(bad), "{bad:?}");
        }
        let m = Manifest::embedded();
        assert_eq!(m.port("darlinglucia").unwrap().exe, ["DarlingLucia Launcher.exe"]);
    }

    #[test]
    fn options_only_in_safe_shapes() {
        let port = |opt: &str| {
            let raw = format!(r#"{{"version":1,"ports":[{{"id":"p","name":"P","repo":"a/p","variants":{{"any":{{"asset":"p.zip"}}}},
                "launch":{{"envPrefixes":["LARP_"]}},"options":[{opt}]}}]}}"#);
            Manifest::parse(raw.as_bytes()).unwrap().ports[0].options.len()
        };
        assert_eq!(port(r#"{"key":"console","label":"Console","kind":"arg","name":"--console","values":[{"value":"series-s","label":"Series S"}],"source":"README L1"}"#), 1);
        assert_eq!(port(r#"{"key":"fps","label":"FPS","kind":"env","name":"LARP_FRAME_RATE","values":[{"value":"60","label":"60"}],"source":"L2"}"#), 1);
        assert_eq!(port(r#"{"key":"s","label":"S","kind":"flag","values":[{"value":"--series-x","label":"X"}],"source":"L3"}"#), 1);
        assert_eq!(port(r#"{"key":"fps","label":"FPS","kind":"env","name":"CLANCY_FRAME_RATE","values":[{"value":"60","label":"60"}],"source":"L2"}"#), 0, "another port's prefix");
        assert_eq!(port(r#"{"key":"fps","label":"FPS","kind":"env","name":"PATH","values":[{"value":"x","label":"x"}],"source":"L2"}"#), 0);
        assert_eq!(port(r#"{"key":"c","label":"C","kind":"arg","name":"--console","values":[{"value":"a b","label":"x"}],"source":"L1"}"#), 0, "no spaces in values");
        assert_eq!(port(r#"{"key":"c","label":"C","kind":"arg","name":"--console","values":[{"value":"&calc","label":"x"}],"source":"L1"}"#), 0);
        assert_eq!(port(r#"{"key":"c","label":"C","kind":"arg","name":"console","values":[{"value":"a","label":"x"}],"source":"L1"}"#), 0);
        assert_eq!(port(r#"{"key":"c","label":"C","kind":"flag","values":[{"value":"series-x","label":"x"}],"source":"L1"}"#), 0);
        assert_eq!(port(r#"{"key":"c","label":"C","kind":"arg","name":"--console","values":[{"value":"a","label":"x"}],"source":""}"#), 0, "source required");
    }

    #[test]
    fn one_bad_entry_never_drops_the_block_list_or_the_lab_switch() {
        let raw = br#"{"version":1,"lab":false,
          "ports":[{"id":"ok","name":"A","repo":"a/b","variants":{"any":{"asset":"x.zip"}}},
                   {"id":"novo","name":"N","repo":"a/n","state":"arquivado","variants":{"any":{"asset":"n.zip"}}},
                   {"id":"tipo","name":"T","repo":"a/t","exe":"a.exe","variants":{"any":{"asset":"t.zip"}}},
                   {"id":"opt","name":"O","repo":"a/o","variants":{"any":{"asset":"o.zip"}},
                    "options":[{"key":"k","label":"K","kind":"file","values":[{"value":"a","label":"a"}],"source":"L1"}]}],
          "mods":[{"nope":1}],"featured":[7],"runtimes":{"sdl3":"x"},
          "blocked":[{"id":"vodka","reason":"pedido do autor"},{"id":"larp","reason":5},"gellhorn",{"reason":"sem id"}]}"#;
        let m = Manifest::parse(raw).expect("one bad entry does not reject the file");
        assert_eq!(m.ports.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["ok", "opt"]);
        assert!(m.port("opt").unwrap().options.is_empty(), "only the unknown option goes");
        assert!(!m.lab, "the Lab switch still works");
        assert_eq!(m.blocked("vodka").unwrap().reason, "pedido do autor");
        assert!(m.blocked("larp").is_some() && m.blocked("gellhorn").is_some());
        assert!(m.mods.is_empty() && m.featured.is_empty() && m.runtimes.is_empty());
        let featured = serde_json::from_slice::<serde_json::Value>(crate::config::EMBEDDED_MANIFEST.as_bytes()).unwrap()["featured"][0].clone();
        let raw = serde_json::json!({"version":1,"featured":[{"key":5}, featured]}).to_string();
        assert_eq!(Manifest::parse(raw.as_bytes()).unwrap().featured.len(), 1, "a bad featured entry does not hide the good one");
        assert!(!Manifest::parse(br#"{"version":1,"lab":"false"}"#).unwrap().lab, "a malformed switch fails closed");
        assert!(Manifest::parse(br#"{"version":"1"}"#).is_none());
        assert!(Manifest::parse(b"[]").is_none());
    }

    #[test]
    fn a_new_option_kind_or_vendor_drops_only_that_item() {
        let raw = br#"{"version":1,"ports":[{"id":"p","name":"P","repo":"a/p","launch":{"envPrefixes":["LARP_"]},
            "variants":{"nvidia":{"asset":"p-nv.zip"},"intel":{"asset":"p-intel.zip","arch":["xe"]},"amd":{"assets":["x"]}},
            "runtimes":["sdl3","xess"],
            "winget":[{"id":"Microsoft.VCRedist.2015+.x64","label":"VC++","check":"{windows}\\System32\\x.dll"},{"id":"Google.Chrome","label":"x","check":"{windows}\\x"},{"novo":1}],
            "options":[{"key":"console","label":"Console","kind":"arg","name":"--console","values":[{"value":"series-s","label":"S"}],"source":"L1"},
                       {"key":"cfg","label":"Cfg","kind":"file","values":[{"value":"a","label":"a"}],"source":"L2"}]}]}"#;
        let m = Manifest::parse(raw).unwrap();
        let p = m.port("p").expect("the port stays");
        assert_eq!(p.options.iter().map(|o| o.key.as_str()).collect::<Vec<_>>(), ["console"]);
        assert_eq!(p.variants.keys().collect::<Vec<_>>(), ["nvidia"], "unknown vendor and a broken amd entry go alone");
        assert_eq!(p.runtimes, ["sdl3"]);
        assert_eq!(p.winget.len(), 1);
    }

    #[test]
    fn launch_values_stay_inside_the_port_and_game_folders() {
        let port = |launch: &str, extra: &str| {
            let raw = format!(r#"{{"version":1,"ports":[{{"id":"p","name":"P","repo":"a/p","variants":{{"any":{{"asset":"p.zip"}}}},"launch":{launch}{extra}}}]}}"#);
            Manifest::parse(raw.as_bytes()).unwrap().ports.len()
        };
        assert_eq!(port(r#"{"args":["run","{gameExe}","--execute"],"env":{"LARP_DLSS_PATH":"{portDir}\\dlss"},"envPrefixes":["LARP_"]}"#, ""), 1);
        assert_eq!(port(r#"{"env":{"LARP_DLSS_PATH":"\\\\atacante\\s\\dlss"},"envPrefixes":["LARP_"]}"#, ""), 0, "UNC");
        assert_eq!(port(r#"{"env":{"LARP_DLSS_PATH":"C:\\x\\dlss"},"envPrefixes":["LARP_"]}"#, ""), 0, "absolute path");
        assert_eq!(port(r#"{"env":{"LARP_DLSS_PATH":"{portDir}\\..\\..\\x"},"envPrefixes":["LARP_"]}"#, ""), 0, "climbs out");
        assert_eq!(port(r#"{"env":{"LARP_X":"{portDir}x"},"envPrefixes":["LARP_"]}"#, ""), 0, "glued to the folder name");
        assert_eq!(port(r#"{"env":{"PATH":"{portDir}"},"envPrefixes":["LARP_"]}"#, ""), 0, "only the port's own variables");
        assert_eq!(port(r#"{"args":["\\\\h\\s\\x.dll"]}"#, ""), 0);
        assert_eq!(port(r#"{"args":["--log","/tmp/x"]}"#, ""), 0);
        assert_eq!(port(r#"{"args":["%APPDATA%"]}"#, ""), 0);
        let m = Manifest::parse(br#"{"version":1,"ports":[{"id":"p","name":"P","repo":"a/p","subdir":"","cleanDirs":["Content"],"variants":{"any":{"asset":"p.zip"}}}]}"#).unwrap();
        assert_eq!(m.ports[0].subdir, "p", "never the game folder itself, so cleanDirs stay inside the port");
    }

    #[test]
    fn repo_id_is_read_and_every_live_repo_has_one() {
        let m = Manifest::embedded();
        assert_eq!(m.port("vodka").unwrap().repo_id, Some(1486230957));
        assert!(m.blocked("cnf").is_some() && m.blocked("eikkapine-s-amd-victory-build").is_some(), "authors whose account is gone");
        let without: Vec<&str> = m.ports.iter().filter(|p| p.repo_id.is_none() && p.state == State::Ok && m.blocked(&p.id).is_none()).map(|p| p.id.as_str()).collect();
        assert_eq!(without, ["larp-amd", "victory-bogdy", "darner", "victory-nvidia"], "only repos GitHub answers 451 for");
        assert!(m.mods.iter().all(|x| x.host.is_some() || x.repo_id.is_some()));
    }

    #[test]
    fn an_older_published_copy_never_replaces_the_built_in_one() {
        let embedded = Manifest::embedded();
        assert!(embedded.revision >= 2026121901);
        let old = Manifest::parse(br#"{"version":1,"lab":false,"ports":[],"blocked":[{"id":"vodka","reason":"r"}]}"#).unwrap();
        let (m, used) = old.over(embedded.clone());
        assert!(!used && m.port("vodka").is_some() && m.featured.len() == 1, "the newer built-in list stays");
        assert!(m.blocked("vodka").is_some() && !m.lab, "but the old copy's block list and Lab switch still count");
        let newer = format!(r#"{{"version":1,"revision":{},"ports":[]}}"#, embedded.revision + 1);
        let (m, used) = Manifest::parse(newer.as_bytes()).unwrap().over(embedded);
        assert!(used && m.ports.is_empty());
    }

    #[test]
    fn lab_switch() {
        assert!(Manifest::parse(br#"{"version":1}"#).unwrap().lab);
        assert!(!Manifest::parse(br#"{"version":1,"lab":false}"#).unwrap().lab);
        assert!(Manifest::parse(crate::config::EMBEDDED_MANIFEST.as_bytes()).unwrap().lab);
    }

    #[test]
    fn picks_variant_by_vendor() {
        let raw = br#"{"version":1,"ports":[{"id":"p","name":"P","repo":"a/b",
            "variants":{"nvidia":{"asset":"nv.zip","required":true},"amd":{"asset":"amd.zip","required":true}}}]}"#;
        let m = Manifest::parse(raw).unwrap();
        let p = m.port("p").unwrap();
        assert_eq!(p.variant(Vendor::Amd).unwrap().0, "amd");
        assert_eq!(p.variant(Vendor::Nvidia).unwrap().0, "nvidia");
        assert_eq!(p.variant(Vendor::Unknown).unwrap().0, "nvidia");
        assert!(p.has_vendor_variants());
    }
}
