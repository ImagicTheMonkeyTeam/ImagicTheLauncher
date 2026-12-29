use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Build {
    pub id: String,
    pub name: String,
    pub repo: Option<String>,
    pub retired: bool,
    pub score: Option<f64>,
    pub playable: bool,
    pub fps: Option<f64>,
    pub nvidia: Option<VendorStat>,
    pub amd: Option<VendorStat>,
    pub intel: Option<VendorStat>,
    pub works: Option<f64>,
    pub crashes_per_hour: Option<f64>,
    pub vram_gb: Option<f64>,
    pub ram_gb: Option<f64>,
    pub testers: u64,
    pub held: bool,
    pub burst: bool,
    pub need: Option<Need>,
    pub fps_range: Option<[f64; 2]>,
    pub features: BTreeMap<String, f64>,
    pub with_evidence: u64,
}

/// Reports still missing before PortWatch measures each track (it shows "needs N reports").
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Need {
    pub perf: u64,
    pub cards: u64,
    pub render: u64,
    pub memory: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct VendorStat {
    pub reports: u64,
    pub fps: Option<f64>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Catalog {
    pub updated: String,
    pub testers: u64,
    pub reports: u64,
    pub builds: Vec<Build>,
}

impl Catalog {
    pub fn build(&self, id: &str) -> Option<&Build> {
        self.builds.iter().find(|b| b.id == id)
    }

    // GitHub `owner/name` only: PortWatch also lists GitLab and Radicle addresses.
    pub fn github_repo(&self, id: &str) -> Option<String> {
        self.build(id)?.repo.clone().filter(|r| crate::manifest::valid_repo(r))
    }
}

/// Direction overrides and invisible marks (U+200B-U+200F, U+202A-U+202E, U+2066-U+2069, U+FEFF)
/// would let a name show reversed or pass for another one.
fn invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{061C}')
}

pub fn clean(text: &str, max: usize) -> String {
    text.chars()
        .filter(|c| !invisible(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}

fn num(value: &Value, path: &[&str]) -> Option<f64> {
    path.iter().try_fold(value, |v, k| v.get(k))?.as_f64().filter(|n| n.is_finite())
}

fn count(value: &Value, path: &[&str]) -> u64 {
    num(value, path).map(|n| n.max(0.0) as u64).unwrap_or(0)
}

fn need(build: &Value) -> Option<Need> {
    let n = build.get("need").filter(|n| n.is_object())?;
    Some(Need { perf: count(n, &["perf"]), cards: count(n, &["cards"]), render: count(n, &["render"]), memory: count(n, &["memory"]) })
}

fn fps_range(build: &Value) -> Option<[f64; 2]> {
    let r = build.get("fpsRange")?.as_array()?;
    let (lo, hi) = (r.first()?.as_f64()?, r.get(1)?.as_f64()?);
    (lo.is_finite() && hi.is_finite() && 0.0 <= lo && lo <= hi).then_some([lo, hi])
}

fn features(build: &Value) -> BTreeMap<String, f64> {
    let Some(map) = build.get("features").and_then(Value::as_object) else { return BTreeMap::new() };
    map.iter()
        .filter_map(|(k, v)| Some((clean(k, 30), v.as_f64().filter(|x| (0.0..=1.0).contains(x))?)))
        .filter(|(k, _)| !k.is_empty())
        .take(20)
        .collect()
}

fn vendor(build: &Value, name: &str) -> Option<VendorStat> {
    let stat = build.get("byVendor")?.get(name)?;
    stat.is_object().then(|| VendorStat { reports: count(stat, &["reports"]), fps: num(stat, &["fps"]) })
}

pub fn parse(bytes: &[u8]) -> Option<Catalog> {
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let builds = root.as_object()?.get("builds")?.as_object()?;
    let mut list: Vec<Build> = builds
        .iter()
        .filter(|(_, b)| b.is_object())
        .map(|(id, b)| Build {
            id: clean(id, 80),
            name: clean(b.get("name").and_then(Value::as_str).unwrap_or(id), 60),
            repo: b.get("repo").and_then(Value::as_str).map(|r| clean(r, 120)).filter(|r| !r.is_empty()),
            retired: b.get("status").and_then(Value::as_str) == Some("retired"),
            score: num(b, &["lab", "score"]),
            playable: b.get("lab").and_then(|l| l.get("playable")).and_then(Value::as_bool).unwrap_or(false),
            fps: num(b, &["gta", "fps"]),
            nvidia: vendor(b, "NVIDIA"),
            amd: vendor(b, "AMD"),
            intel: vendor(b, "Intel"),
            works: num(b, &["worksShare"]),
            crashes_per_hour: num(b, &["crashesPerHour"]),
            vram_gb: num(b, &["gta", "vramGb"]),
            ram_gb: num(b, &["gta", "ramGb"]),
            testers: count(b, &["testers"]),
            held: b.get("status").and_then(Value::as_str) == Some("held"),
            burst: b.get("burst").and_then(Value::as_bool).unwrap_or(false),
            need: need(b),
            fps_range: fps_range(b),
            features: features(b),
            with_evidence: count(b, &["withEvidence"]),
        })
        .collect();
    list.sort_by(|a, b| {
        let score = |x: &Build| x.score.unwrap_or(f64::NEG_INFINITY);
        score(b).total_cmp(&score(a)).then(b.testers.cmp(&a.testers))
    });
    Some(Catalog {
        updated: clean(root.get("updated").and_then(Value::as_str).unwrap_or(""), 40),
        testers: count(&root, &["totals", "testers"]),
        reports: count(&root, &["totals", "reports"]),
        builds: list,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Unknown,
}

impl Build {
    fn stat(&self, vendor: Vendor) -> Option<&VendorStat> {
        match vendor {
            Vendor::Nvidia => self.nvidia.as_ref(),
            Vendor::Amd => self.amd.as_ref(),
            Vendor::Intel => self.intel.as_ref(),
            Vendor::Unknown => None,
        }
    }

    pub fn fps_for(&self, vendor: Vendor) -> Option<f64> {
        self.stat(vendor).filter(|s| s.reports > 0).and_then(|s| s.fps).or(self.fps)
    }

    pub fn fits(&self, vendor: Vendor, vram_gb: Option<f64>, ram_gb: Option<f64>) -> bool {
        let others = [&self.nvidia, &self.amd, &self.intel].iter().filter_map(|s| s.as_ref()).any(|s| s.reports > 0);
        let mine = self.stat(vendor).map(|s| s.reports).unwrap_or(0);
        let vendor_ok = vendor == Vendor::Unknown || mine > 0 || !others;
        let fits = |need: Option<f64>, have: Option<f64>| match (need, have) {
            // Windows reports an 8 GB card as 7.9: the GB count shown to the person is the one compared.
            (Some(need), Some(have)) => need <= have.round(),
            _ => true,
        };
        self.playable && vendor_ok && fits(self.vram_gb, vram_gb) && fits(self.ram_gb, ram_gb)
    }

    /// "Para o meu PC": fits with up to 1 GB over the PC's GB count (said as "no limite"), and the
    /// reason when it is left out. The first-run recommendation keeps the strict `fits`.
    pub fn fit_note(&self, vendor: Vendor, vram_gb: Option<f64>, ram_gb: Option<f64>) -> (bool, Option<String>) {
        if !self.playable {
            return (false, Some(tr!("O PortWatch ainda não marca como jogável.")));
        }
        let others = [&self.nvidia, &self.amd, &self.intel].iter().filter_map(|s| s.as_ref()).any(|s| s.reports > 0);
        if vendor != Vendor::Unknown && others && self.stat(vendor).is_none_or(|s| s.reports == 0) {
            return (false, Some(tr!("Ninguém relatou rodar com placa da sua marca no PortWatch.")));
        }
        let gb = |v: f64| format!("{v:.1}").trim_end_matches(".0").to_string();
        let gb = |v: f64| crate::i18n::decimal(gb(v));
        let mut tight = None;
        for (need, have, what) in [(self.vram_gb, vram_gb, /* t */ "memória de vídeo"), (self.ram_gb, ram_gb, "RAM")] {
            let (Some(need), Some(have)) = (need, have) else { continue };
            let have = have.round();
            if need > have + 1.0 {
                return (false, Some(tr!("Pede {need} GB de {what}; o seu PC tem {have} GB.", need = gb(need), what = crate::i18n::text(what), have = gb(have))));
            }
            if need > have && tight.is_none() {
                tight = Some(tr!("No limite: pede {need} GB de {what} e o seu PC tem {have} GB. Pode travar ou cair em cenas pesadas.", need = gb(need), what = crate::i18n::text(what), have = gb(have)));
            }
        }
        (true, tight)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/community.json");

    #[test]
    fn names_lose_direction_overrides_and_invisible_marks() {
        assert_eq!(clean("[BR] \u{202E}RB6\u{202C} oficial", 60), "[BR] RB6 oficial");
        assert_eq!(clean("6\u{200B}BR\u{2066}x\u{2069}\u{FEFF}", 60), "6BRx");
        assert_eq!(clean("a\tb\n c", 60), "a b c");
    }

    #[test]
    fn parses_saved_fixture() {
        let catalog = parse(FIXTURE).expect("fixture parses");
        assert!(catalog.builds.len() > 90);
        assert!(catalog.testers > 0 && !catalog.updated.is_empty());
        let vodka = catalog.builds.iter().find(|b| b.id == "vodka").unwrap();
        assert_eq!(vodka.repo.as_deref(), Some("skuza-oss/vodka"));
        assert!(vodka.playable && vodka.score.is_some() && vodka.nvidia.is_some());
        let scores: Vec<f64> = catalog.builds.iter().filter_map(|b| b.score).collect();
        assert!(scores.windows(2).all(|w| w[0] >= w[1]));
        let first_unscored = catalog.builds.iter().position(|b| b.score.is_none()).unwrap();
        assert!(catalog.builds[first_unscored..].iter().all(|b| b.score.is_none()));
    }

    #[test]
    fn github_repo_of_portwatch_only_builds() {
        let catalog = parse(FIXTURE).unwrap();
        assert_eq!(catalog.github_repo("minixs").as_deref(), Some("Androtim/MiniXS"));
        assert_eq!(catalog.github_repo("vilocity"), None);
        assert_eq!(catalog.github_repo("pengvin"), None);
        assert_eq!(catalog.github_repo("larpcity"), None);
        assert_eq!(catalog.github_repo("nao-existe"), None);
    }

    #[test]
    fn rejects_wrong_shape() {
        assert!(parse(b"[]").is_none());
        assert!(parse(b"{\"builds\":[]}").is_none());
        assert!(parse(b"not json").is_none());
        assert!(parse(b"{\"builds\":{}}").is_some());
    }

    #[test]
    fn sanitizes_text_and_bad_numbers() {
        let raw = br#"{"builds":{"x":{"name":"a\u0007b\nc        d","repo":"","lab":{"score":"nan","playable":true},
            "gta":{"fps":"rapido"},"testers":-3}}}"#;
        let b = &parse(raw).unwrap().builds[0];
        assert_eq!(b.name, "a b c d");
        assert_eq!(b.repo, None);
        assert_eq!(b.score, None);
        assert_eq!(b.fps, None);
        assert_eq!(b.testers, 0);
        assert_eq!(clean(&"x".repeat(100), 60).len(), 60);
    }

    #[test]
    fn unused_fields_from_fixture() {
        let catalog = parse(FIXTURE).unwrap();
        assert_eq!(catalog.builds.iter().filter(|b| b.burst).count(), 4);
        let dexnom = catalog.builds.iter().find(|b| b.id == "dexnom").unwrap();
        assert_eq!(dexnom.need, Some(Need { perf: 3, cards: 0, render: 0, memory: 2 }));
        let v = catalog.builds.iter().find(|b| b.id == "victory-nvidia").unwrap();
        assert_eq!(v.fps_range, Some([8.7, 9.5]));
        assert_eq!(v.features.get("water"), Some(&0.84));
        assert_eq!(v.with_evidence, 37);
        let raw = br#"{"builds":{"x":{"status":"held","burst":"sim","fpsRange":[30,10],"need":[],
            "features":{"luz":2,"agua":0.5,"ceu":"x"}}}}"#;
        let b = &parse(raw).unwrap().builds[0];
        assert!(b.held && !b.burst && !b.retired);
        assert_eq!((b.fps_range, b.need.clone()), (None, None));
        assert_eq!(b.features.len(), 1);
    }

    #[test]
    fn ties_break_by_testers() {
        let raw = br#"{"builds":{"a":{"lab":{"score":50},"testers":1},"b":{"lab":{"score":50},"testers":9},"c":{"testers":99}}}"#;
        let ids: Vec<_> = parse(raw).unwrap().builds.into_iter().map(|b| b.id).collect();
        assert_eq!(ids, ["b", "a", "c"]);
    }

    #[test]
    fn filter_for_my_pc() {
        let raw = br#"{"builds":{"x":{"lab":{"playable":true},"gta":{"fps":20,"vramGb":12,"ramGb":16},
            "byVendor":{"NVIDIA":{"reports":5,"fps":30}}}}}"#;
        let b = &parse(raw).unwrap().builds[0];
        assert!(b.fits(Vendor::Nvidia, Some(11.5), Some(16.0)));
        assert!(!b.fits(Vendor::Amd, Some(16.0), Some(32.0)));
        assert!(!b.fits(Vendor::Nvidia, Some(8.0), Some(32.0)));
        assert!(!b.fits(Vendor::Nvidia, Some(16.0), Some(8.0)));
        assert!(b.fits(Vendor::Unknown, None, None));
        assert_eq!(b.fps_for(Vendor::Nvidia), Some(30.0));
        assert_eq!(b.fps_for(Vendor::Amd), Some(20.0));
    }
}
