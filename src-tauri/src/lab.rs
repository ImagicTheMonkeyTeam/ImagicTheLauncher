use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

use crate::cache::{self, FetchError, Fetched};
use crate::manifest::valid_repo;
use crate::portwatch::clean;

// The owner of PortWatch asked for at least 15 minutes per URL, reload button included.
const MIN_TTL: u64 = 15 * 60;

/// Reads `<base><path>` through the disk cache, or nothing at all when the manifest turned the Lab off.
#[allow(clippy::too_many_arguments)]
pub async fn get(
    client: &reqwest::Client,
    dir: &Path,
    base: &str,
    enabled: bool,
    path: &str,
    ttl: u64,
    max_bytes: usize,
    valid: impl Fn(&[u8]) -> bool,
) -> Result<Option<Fetched>, FetchError> {
    if !enabled {
        return Ok(None);
    }
    cache::fetch(client, dir, &format!("{base}{path}"), ttl.max(MIN_TTL), false, max_bytes, valid).await.map(Some)
}

pub fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The PortWatch Lab report page with this build already chosen (the site reads the id from the
/// hash). Nothing else can be filled through the address; the person sends it with their account.
pub fn report_url(id: &str) -> Option<String> {
    (!id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
        .then(|| format!("{}lab/#report/{id}", crate::config::PORTWATCH_SITE))
}

fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key)?.as_f64().filter(|n| n.is_finite() && *n >= 0.0)
}

fn count(v: &Value, key: &str) -> u64 {
    num(v, key).map(|n| n as u64).unwrap_or(0)
}

fn text(v: &Value, key: &str, max: usize) -> String {
    clean(v.get(key).and_then(Value::as_str).unwrap_or(""), max)
}

fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v.get(key).and_then(Value::as_array).into_iter().flatten()
}

// ---------- /api/lab/stats/<id> ----------

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CardFps {
    pub card: String,
    pub n: u64,
    pub median: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DayFps {
    pub day: String,
    pub n: u64,
    pub median: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VramCap {
    pub gb: f64,
    pub reports: u64,
    pub out: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub days: u64,
    pub testers: u64,
    pub reports: u64,
    pub hours: Option<f64>,
    pub fps_n: u64,
    pub fps_median: Option<f64>,
    pub fps_p25: Option<f64>,
    pub fps_p75: Option<f64>,
    pub by_card: Vec<CardFps>,
    pub daily: Vec<DayFps>,
    pub crash_free: u64,
    pub sessions: u64,
    pub crashes_per_hour: Option<f64>,
    pub vram: Vec<VramCap>,
    pub vram_out: u64,
    pub vram_answered: u64,
}

/// `Some(None)`: PortWatch answered "No stats for that build." `None`: a shape we do not know.
pub fn parse_stats(bytes: &[u8]) -> Option<Option<Stats>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let root = value.as_object()?;
    if root.contains_key("error") && !root.contains_key("modes") {
        return Some(None);
    }
    let modes = root.get("modes")?.as_object()?;
    let Some(on) = modes.get("on").or_else(|| modes.values().next()).filter(|m| m.is_object()) else {
        return Some(None);
    };
    let null = Value::Null;
    let fps = on.get("fps").unwrap_or(&null);
    let crashes = on.get("crashes").unwrap_or(&null);
    let vram = on.get("vram").unwrap_or(&null);
    let by_card = list(fps, "byCard")
        .filter_map(|c| Some(CardFps { card: text(c, "card", 40), n: count(c, "n"), median: num(c, "median")? }))
        .filter(|c| !c.card.is_empty() && c.n > 0)
        .take(40)
        .collect();
    let daily = list(fps, "daily")
        .filter_map(|d| {
            let day = text(d, "day", 10);
            let ok = day.len() == 10 && day.chars().all(|c| c.is_ascii_digit() || c == '-');
            ok.then_some(DayFps { median: num(d, "median")?, n: count(d, "n"), day })
        })
        .take(60)
        .collect();
    let caps = list(vram, "byCap")
        .filter_map(|c| Some(VramCap { gb: num(c, "gb")?, reports: count(c, "reports"), out: count(c, "out").min(count(c, "reports")) }))
        .filter(|c| c.reports > 0)
        .take(30)
        .collect();
    Some(Some(Stats {
        days: count(&value, "days"),
        testers: count(on, "testers"),
        reports: count(on, "reports"),
        hours: num(on, "hours"),
        fps_n: count(fps, "n"),
        fps_median: num(fps, "median"),
        fps_p25: num(fps, "p25"),
        fps_p75: num(fps, "p75"),
        by_card,
        daily,
        crash_free: count(crashes, "crashFree").min(count(crashes, "sessions")),
        sessions: count(crashes, "sessions"),
        crashes_per_hour: num(crashes, "perHour"),
        vram: caps,
        vram_out: count(vram, "out"),
        vram_answered: count(vram, "answered"),
    }))
}

// ---------- matching the user's PC to PortWatch names ----------

const NOISE: &[&str] = &["NVIDIA", "GEFORCE", "AMD", "RADEON", "INTEL", "GPU", "GRAPHICS", "R", "TM", "PROCESSOR", "CORE", "GEN", "SERIES"];

fn words(name: &str, drop_core: bool) -> Vec<String> {
    name.to_ascii_uppercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty() && !NOISE.contains(w) || (!drop_core && *w == "CORE"))
        .map(String::from)
        .collect()
}

fn gpu_words(name: &str) -> Vec<String> {
    words(name, true)
}

// "RTX 3060 12GB" -> ("RTX 3060", Some(12))
fn split_gb(card: &str) -> (&str, Option<f64>) {
    match card.rsplit_once(' ') {
        Some((base, last)) if last.to_ascii_uppercase().ends_with("GB") => {
            (base, last[..last.len() - 2].parse::<f64>().ok())
        }
        _ => (card, None),
    }
}

/// The PortWatch name of the user's card: same words once brand noise is gone, and the right
/// memory size when PortWatch splits a model by it ("RTX 3060 12GB" / "RTX 3060 8GB").
pub fn match_card<'a>(system: &str, vram_gb: Option<f64>, cards: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mine = gpu_words(system);
    if mine.is_empty() {
        return None;
    }
    let mut plain = None;
    for card in cards {
        let (base, gb) = split_gb(card);
        if gpu_words(base) != mine {
            continue;
        }
        match gb {
            None => plain = plain.or(Some(card.to_string())),
            Some(gb) if vram_gb.is_some_and(|v| (v - gb).abs() < 1.5) => return Some(card.to_string()),
            Some(_) => {}
        }
    }
    plain
}

/// The longest PortWatch CPU name whose words all appear, in order, in the Windows name.
pub fn match_cpu<'a>(system: &str, cpus: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mine = format!(" {} ", words(system, false).join(" "));
    cpus.into_iter()
        .filter(|c| {
            let w = words(c, false);
            !w.is_empty() && mine.contains(&format!(" {} ", w.join(" ")))
        })
        .max_by_key(|c| c.len())
        .map(String::from)
}

/// (brand, generation, tier, laptop) of an NVIDIA RTX/GTX or AMD RX card: RTX 4060 -> ('n', 4, 6),
/// RX 7800 XT -> ('a', 7, 8), RX 9070 -> ('a', 8, 7) so RDNA4 sits next to RDNA3.
pub fn class_of(name: &str) -> Option<(char, u32, u32, bool)> {
    let w = gpu_words(name);
    let brand = w.iter().position(|t| t == "RTX" || t == "GTX" || t == "RX")?;
    let n: u32 = w.get(brand + 1)?.parse().ok()?;
    let laptop = w.iter().any(|t| t == "LAPTOP");
    match w[brand].as_str() {
        "RX" if n >= 9000 => Some(('a', 8, (n / 10) % 10, laptop)),
        "RX" if (5000..9000).contains(&n) => Some(('a', n / 1000, (n / 100) % 10, laptop)),
        "RX" if (400..1000).contains(&n) => Some(('a', 4, (n / 10) % 10, laptop)),
        "RTX" | "GTX" if (1000..10000).contains(&n) => Some(('n', n / 1000, (n / 10) % 10, laptop)),
        _ => None,
    }
}

fn same_class(a: (char, u32, u32, bool), b: (char, u32, u32, bool)) -> bool {
    a.0 == b.0 && a.2 == b.2 && a.3 == b.3 && a.1.abs_diff(b.1) <= 1
}

// ---------- /api/lab/samples ----------

#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub gpu: usize,
    pub cpu: Option<usize>,
    pub ram: f64,
    pub linux: bool,
    pub fps: Option<f64>,
    pub out_of_vram: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Samples {
    pub gpus: Vec<String>,
    pub cpus: Vec<String>,
    pub builds: Vec<(String, Vec<Sample>)>,
}

fn sample(row: &Value, gpus: usize, cpus: usize) -> Option<Sample> {
    let r = row.as_array().filter(|r| r.len() >= 8)?;
    let index = |v: &Value| v.as_i64().filter(|i| *i >= 0).map(|i| i as usize);
    let gpu = index(&r[0]).filter(|i| *i < gpus)?;
    Some(Sample {
        gpu,
        cpu: index(&r[1]).filter(|i| *i < cpus),
        ram: r[2].as_f64().unwrap_or(0.0),
        linux: r[3].as_i64() == Some(2),
        fps: r[5].as_f64().filter(|f| f.is_finite() && *f > 0.0 && *f < 1000.0),
        out_of_vram: r[7].as_u64().unwrap_or(0) & 4 != 0,
    })
}

pub fn parse_samples(bytes: &[u8]) -> Option<Samples> {
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let names = |key: &str| -> Option<Vec<String>> {
        Some(root.get(key)?.as_array()?.iter().map(|v| clean(v.as_str().unwrap_or(""), 40)).collect())
    };
    let (gpus, cpus) = (names("gpus")?, names("cpus")?);
    let builds = root
        .get("builds")?
        .as_array()?
        .iter()
        .filter_map(|b| {
            let id = text(b, "id", 80);
            // "on" is the track the site's own charts use; the other mode is empty today.
            let rows = b.get("modes")?.get("on")?.as_array()?;
            safe_id(&id).then(|| (id, rows.iter().filter_map(|r| sample(r, gpus.len(), cpus.len())).collect()))
        })
        .collect();
    Some(Samples { gpus, cpus, builds })
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    pub fps: f64,
    pub low: f64,
    pub high: f64,
    pub reports: usize,
    pub basis: String,
    pub vram_out: usize,
    pub vram_of: usize,
}

pub struct Pc<'a> {
    pub gpu: Option<&'a str>,
    pub vram_gb: Option<f64>,
    pub ram_gb: Option<f64>,
    pub cpu: Option<&'a str>,
}

const RULES: [(&str, usize); 5] = [
    (/* t */ "PCs com placa e CPU iguais às suas", 3),
    (/* t */ "PCs com a mesma placa e RAM parecida", 3),
    (/* t */ "PCs com a mesma placa", 3),
    (/* t */ "PCs com placa da mesma faixa e RAM parecida", 5),
    (/* t */ "PCs com placa da mesma faixa", 5),
];

fn quantile(sorted: &[f64], q: f64) -> f64 {
    let pos = q * (sorted.len() - 1) as f64;
    let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
    let v = sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64);
    (v * 10.0).round() / 10.0
}

/// Our method: the narrowest group of reports from PCs like this one that has enough reports
/// (same card and CPU, same card and RAM, same card, then cards of the same tier one generation
/// apart), its median FPS and the band where the middle 80% fall. Linux reports are left out.
pub fn estimate(samples: &Samples, rows: &[Sample], pc: &Pc) -> Option<Estimate> {
    let card = pc.gpu.and_then(|g| match_card(g, pc.vram_gb, samples.gpus.iter().map(String::as_str)));
    let card = card.and_then(|c| samples.gpus.iter().position(|g| *g == c));
    let cpu = pc.cpu.and_then(|c| match_cpu(c, samples.cpus.iter().map(String::as_str)));
    let cpu = cpu.and_then(|c| samples.cpus.iter().position(|x| *x == c));
    let class = pc.gpu.and_then(class_of);
    let classes: Vec<_> = samples.gpus.iter().map(|g| class_of(g)).collect();
    let same_ram = |s: &Sample| pc.ram_gb.is_some_and(|r| (s.ram - r).abs() <= r * 0.2);
    let same_card = |s: &Sample| Some(s.gpu) == card;
    let near_card = |s: &Sample| matches!((class, classes[s.gpu]), (Some(a), Some(b)) if same_class(a, b));
    let keep = |rule: usize, s: &Sample| match rule {
        0 => same_card(s) && cpu.is_some() && s.cpu == cpu,
        1 => same_card(s) && same_ram(s),
        2 => same_card(s),
        3 => near_card(s) && same_ram(s),
        _ => near_card(s),
    };
    RULES.iter().enumerate().find_map(|(rule, (basis, min))| {
        let group: Vec<&Sample> = rows.iter().filter(|s| !s.linux && keep(rule, s)).collect();
        let mut fps: Vec<f64> = group.iter().filter_map(|s| s.fps).collect();
        if fps.len() < *min {
            return None;
        }
        fps.sort_by(f64::total_cmp);
        Some(Estimate {
            fps: quantile(&fps, 0.5),
            low: quantile(&fps, 0.1),
            high: quantile(&fps, 0.9),
            reports: fps.len(),
            basis: crate::i18n::text(basis),
            vram_out: group.iter().filter(|s| s.out_of_vram).count(),
            vram_of: group.len(),
        })
    })
}

// ---------- /api/lab/builds ----------

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Shot {
    pub url: String,
    pub show: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Coming {
    pub id: String,
    pub name: String,
    pub repo: Option<String>,
    pub repo_url: Option<String>,
    pub endorsements: u64,
    pub created: Option<u64>,
    pub devs: Vec<String>,
    pub body: String,
    pub gallery: Vec<Shot>,
    pub in_launcher: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ComingList {
    pub needed: u64,
    pub builds: Vec<Coming>,
}

fn plain_url(url: &str) -> bool {
    url.starts_with("https://") && url.len() < 400 && !url.contains(|c: char| c.is_whitespace() || c.is_control() || "\"'<>\\".contains(c))
}

/// Link for a PortWatch `repo`: GitHub `owner/name`, or `gitlab.com/...` / `codeberg.org/...`.
pub fn repo_url(repo: &str) -> Option<String> {
    if valid_repo(repo) {
        return Some(format!("https://github.com/{repo}"));
    }
    let (host, path) = repo.split_once('/')?;
    (["gitlab.com", "codeberg.org"].contains(&host) && path.split('/').count() >= 2 && path.split('/').all(|p| valid_repo(&format!("{p}/x"))))
        .then(|| format!("https://{repo}"))
}

fn markdown(v: &Value, key: &str, max: usize) -> String {
    let raw = v.get(key).and_then(Value::as_str).unwrap_or("");
    raw.chars().filter(|c| *c == '\n' || !c.is_control()).take(max).collect::<String>().trim().to_string()
}

pub fn parse_builds(bytes: &[u8]) -> Option<ComingList> {
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let all = root.get("builds")?.as_array()?;
    let mut builds: Vec<(u64, Coming)> = all
        .iter()
        .filter(|b| b.get("status").and_then(Value::as_str) == Some("nominated"))
        .filter_map(|b| {
            let id = text(b, "id", 80);
            safe_id(&id).then_some(())?;
            let repo = Some(text(b, "repo", 120)).filter(|r| !r.is_empty());
            let null = Value::Null;
            let about = b.get("about").filter(|a| a.is_object()).unwrap_or(&null);
            Some((
                count(b, "endorse_points"),
                Coming {
                    name: Some(text(b, "name", 60)).filter(|s| !s.is_empty()).unwrap_or_else(|| id.clone()),
                    id,
                    repo_url: repo.as_deref().and_then(repo_url),
                    repo,
                    endorsements: count(b, "endorsements"),
                    created: num(b, "created_at").map(|ms| (ms / 1000.0) as u64),
                    devs: list(about, "devs").map(|d| text(d, "name", 60)).filter(|n| !n.is_empty()).take(5).collect(),
                    body: markdown(about, "body", 6000),
                    gallery: list(about, "gallery")
                        .filter_map(Value::as_str)
                        .filter(|u| plain_url(u))
                        .take(12)
                        .map(|u| Shot { url: u.into(), show: crate::mods::safe_image(u) })
                        .collect(),
                    in_launcher: None,
                },
            ))
        })
        .collect();
    builds.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.endorsements.cmp(&a.1.endorsements)).then(b.1.created.cmp(&a.1.created)));
    Some(ComingList { needed: count(&root, "endorsementsNeeded"), builds: builds.into_iter().map(|b| b.1).collect() })
}

// ---------- /api/lab/mods ----------

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModRelease {
    pub version: String,
    pub channel: String,
    pub published: Option<u64>,
    pub url: Option<String>,
    pub ports: Vec<String>,
    pub changelog: String,
}

pub fn parse_mods(bytes: &[u8]) -> Option<BTreeMap<String, Vec<ModRelease>>> {
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let all = root.get("mods")?.as_array()?;
    Some(
        all.iter()
            .filter_map(|m| {
                let id = text(m, "id", 80);
                let mut releases: Vec<ModRelease> = list_releases(m);
                releases.sort_by_key(|r| std::cmp::Reverse(r.published));
                releases.truncate(10);
                (!id.is_empty() && !releases.is_empty()).then_some((id, releases))
            })
            .collect(),
    )
}

fn list_releases(m: &Value) -> Vec<ModRelease> {
    list(m, "releases")
        .filter_map(|r| {
            let version = text(r, "version", 40);
            let channel = text(r, "channel", 10);
            (!version.is_empty()).then(|| ModRelease {
                version,
                channel: if ["beta", "alpha"].contains(&channel.as_str()) { channel } else { "release".into() },
                published: num(r, "publishedAt").map(|ms| (ms / 1000.0) as u64),
                url: r.get("externalUrl").and_then(Value::as_str).filter(|u| crate::mods::forge_url(u)).map(String::from),
                ports: list(r, "ports").filter_map(Value::as_str).filter(|p| safe_id(p)).take(30).map(String::from).collect(),
                changelog: markdown(r, "changelog", 2000),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATS: &[u8] = include_bytes!("../tests/fixtures/lab-stats-vodka.json");
    const STATS_404: &[u8] = include_bytes!("../tests/fixtures/lab-stats-404.json");
    const SAMPLES: &[u8] = include_bytes!("../tests/fixtures/lab-samples.json");
    const BUILDS: &[u8] = include_bytes!("../tests/fixtures/lab-builds.json");
    const MODS: &[u8] = include_bytes!("../tests/fixtures/lab-mods.json");

    #[test]
    fn report_page_only_for_safe_ids() {
        assert_eq!(report_url("vodka-rdna").as_deref(), Some("https://portwatch-vi.xyz/lab/#report/vodka-rdna"));
        assert_eq!(report_url(""), None);
        assert_eq!(report_url("Vodka"), None, "the site matches [a-z0-9-] only");
        assert_eq!(report_url("a/../b"), None);
        assert_eq!(report_url("x&y=1"), None);
    }

    #[test]
    fn stats_from_fixture() {
        let s = parse_stats(STATS).unwrap().unwrap();
        assert_eq!((s.days, s.testers, s.reports), (30, 745, 752));
        assert_eq!((s.fps_n, s.fps_median), (736, Some(30.0)));
        assert_eq!(s.by_card[0], CardFps { card: "RTX 5070".into(), n: 61, median: 30.0 });
        assert_eq!(s.daily.len(), 11);
        assert_eq!(s.daily[0].day, "2026-12-09");
        assert_eq!((s.crash_free, s.sessions, s.crashes_per_hour), (648, 752, Some(0.19)));
        let eight = s.vram.iter().find(|c| c.gb == 8.0).unwrap();
        assert_eq!((eight.reports, eight.out), (175, 62));
        assert_eq!(parse_stats(STATS_404), Some(None));
        assert_eq!(parse_stats(b"[]"), None);
        assert_eq!(parse_stats(br#"{"modes":{}}"#), Some(None));
        let odd = parse_stats(br#"{"modes":{"on":{"fps":{"daily":[{"day":"<script>","median":1},{"day":"2026-12-01","median":"x"}],
            "byCard":[{"card":"","n":1,"median":2}]},"crashes":{"crashFree":9,"sessions":2}}}}"#).unwrap().unwrap();
        assert!(odd.daily.is_empty() && odd.by_card.is_empty());
        assert_eq!(odd.crash_free, 2);
    }

    #[test]
    fn matches_windows_names_to_portwatch_cards() {
        let cards = ["RTX 4060", "RTX 4060 Ti 16GB", "RTX 4060 Ti 8GB", "RTX 4060 Laptop", "RTX 3060 12GB", "RTX 3060 8GB", "RX 7800 XT", "Arc A770"];
        let m = |name, vram| match_card(name, vram, cards);
        assert_eq!(m("NVIDIA GeForce RTX 4060", Some(8.0)).as_deref(), Some("RTX 4060"));
        assert_eq!(m("NVIDIA GeForce RTX 4060 Ti", Some(15.7)).as_deref(), Some("RTX 4060 Ti 16GB"));
        assert_eq!(m("NVIDIA GeForce RTX 4060 Ti", Some(7.9)).as_deref(), Some("RTX 4060 Ti 8GB"));
        assert_eq!(m("NVIDIA GeForce RTX 4060 Ti", None), None);
        assert_eq!(m("NVIDIA GeForce RTX 4060 Laptop GPU", Some(8.0)).as_deref(), Some("RTX 4060 Laptop"));
        assert_eq!(m("NVIDIA GeForce RTX 3060", Some(12.0)).as_deref(), Some("RTX 3060 12GB"));
        assert_eq!(m("AMD Radeon RX 7800 XT", Some(16.0)).as_deref(), Some("RX 7800 XT"));
        assert_eq!(m("Intel(R) Arc(TM) A770 Graphics", Some(16.0)).as_deref(), Some("Arc A770"));
        assert_eq!(m("Microsoft Basic Render Driver", None), None);
        let cpus = ["Ryzen 7 5800X", "Ryzen 7 5800X3D", "Core i5-13400F", "Core i5-13400"];
        assert_eq!(match_cpu("AMD Ryzen 7 5800X3D 8-Core Processor", cpus).as_deref(), Some("Ryzen 7 5800X3D"));
        assert_eq!(match_cpu("13th Gen Intel(R) Core(TM) i5-13400F", cpus).as_deref(), Some("Core i5-13400F"));
        assert_eq!(match_cpu("Intel Pentium", cpus), None);
    }

    #[test]
    fn card_classes() {
        assert_eq!(class_of("NVIDIA GeForce RTX 4060"), Some(('n', 4, 6, false)));
        assert_eq!(class_of("RTX 3060 12GB"), Some(('n', 3, 6, false)));
        assert_eq!(class_of("GTX 1660 Super"), Some(('n', 1, 6, false)));
        assert_eq!(class_of("RX 9070 XT"), Some(('a', 8, 7, false)));
        assert_eq!(class_of("AMD Radeon RX 7800 XT"), Some(('a', 7, 8, false)));
        assert_eq!(class_of("RX 580"), Some(('a', 4, 8, false)));
        assert_eq!(class_of("RTX 4060 Laptop"), Some(('n', 4, 6, true)));
        assert_eq!(class_of("Arc B580"), None);
        assert!(same_class(class_of("RTX 4060").unwrap(), class_of("RTX 5060 Ti 16GB").unwrap()));
        assert!(!same_class(class_of("RTX 4060").unwrap(), class_of("RTX 2060").unwrap()));
        assert!(!same_class(class_of("RTX 4060").unwrap(), class_of("RTX 4060 Laptop").unwrap()));
    }

    #[test]
    fn estimate_from_fixture() {
        let samples = parse_samples(SAMPLES).unwrap();
        assert_eq!((samples.gpus.len(), samples.cpus.len()), (93, 129));
        let vodka = &samples.builds.iter().find(|b| b.0 == "vodka").unwrap().1;
        assert!(vodka.len() > 500);
        let pc = Pc { gpu: Some("NVIDIA GeForce RTX 5070"), vram_gb: Some(11.9), ram_gb: Some(31.9), cpu: None };
        let e = estimate(&samples, vodka, &pc).unwrap();
        assert_eq!(e.basis, "PCs com a mesma placa e RAM parecida");
        assert!(e.reports >= 3 && e.low <= e.fps && e.fps <= e.high);
        assert!(e.vram_out <= e.vram_of);
        let laptop = Pc { gpu: Some("NVIDIA GeForce RTX 4050 Laptop GPU"), vram_gb: Some(6.0), ram_gb: None, cpu: None };
        assert!(estimate(&samples, vodka, &laptop).is_none_or(|e| e.reports >= 3));
        assert_eq!(estimate(&samples, vodka, &Pc { gpu: None, vram_gb: None, ram_gb: None, cpu: None }), None);
    }

    #[test]
    fn estimate_rules_by_hand() {
        let s = |gpu, cpu, ram, fps: Option<f64>, linux, out| Sample { gpu, cpu, ram, linux, fps, out_of_vram: out };
        let samples = Samples {
            gpus: vec!["RTX 4060".into(), "RTX 3060 Ti".into(), "RTX 4090".into()],
            cpus: vec!["Ryzen 5 5600".into()],
            builds: vec![],
        };
        let rows = vec![
            s(0, Some(0), 16.0, Some(20.0), false, false),
            s(0, Some(0), 16.0, Some(30.0), false, true),
            s(0, Some(0), 16.0, Some(40.0), false, false),
            s(0, None, 32.0, Some(99.0), true, false),
            s(0, None, 32.0, None, false, true),
            s(1, None, 16.0, Some(10.0), false, false),
            s(2, None, 16.0, Some(90.0), false, false),
        ];
        let pc = |cpu| Pc { gpu: Some("NVIDIA GeForce RTX 4060"), vram_gb: Some(8.0), ram_gb: Some(16.0), cpu };
        let e = estimate(&samples, &rows, &pc(Some("AMD Ryzen 5 5600 6-Core Processor"))).unwrap();
        assert_eq!((e.basis.as_str(), e.fps, e.low, e.high, e.reports), ("PCs com placa e CPU iguais às suas", 30.0, 22.0, 38.0, 3));
        assert_eq!((e.vram_out, e.vram_of), (1, 3));
        let e = estimate(&samples, &rows, &pc(None)).unwrap();
        assert_eq!((e.basis.as_str(), e.reports), ("PCs com a mesma placa e RAM parecida", 3));
        let other = Pc { gpu: Some("NVIDIA GeForce RTX 5060"), vram_gb: Some(8.0), ram_gb: Some(16.0), cpu: None };
        let e = estimate(&samples, &rows, &other);
        assert_eq!(e, None, "only 3 reports with FPS in the x060 tier: below the 5 the wide rule asks for");
    }

    #[test]
    fn coming_from_fixture() {
        let c = parse_builds(BUILDS).unwrap();
        assert_eq!(c.needed, 5);
        assert_eq!(c.builds.len(), 25);
        let vdl = c.builds.iter().find(|b| b.id == "vdl-fsr").unwrap();
        assert_eq!(vdl.repo_url.as_deref(), Some("https://github.com/HJY-hajiyang/VDL-FSR"));
        assert!(!vdl.body.is_empty() && vdl.gallery.len() == 4 && vdl.gallery.iter().all(|g| g.show));
        let freaky = c.builds.iter().find(|b| b.id == "freaky-larp").unwrap();
        assert_eq!(freaky.repo_url.as_deref(), Some("https://gitlab.com/freaky-larp-group/freaky-larp"));
        assert!(c.builds.iter().all(|b| b.id != "vodka" && b.id != "yotikz"), "only nominated builds");
        assert_eq!(repo_url("codefloe.com/a/b"), None);
        assert_eq!(repo_url("gitlab.com/a/../b"), None);
        let raw = br#"{"builds":[{"id":"x","status":"nominated","about":{"gallery":["http://a.png","https://i.imgur.com/a.jpg",
            "https://raw.githubusercontent.com/a/b/c.png","https://x.y/a b.png"],"body":"a\u0007b\nc"}}]}"#;
        let x = &parse_builds(raw).unwrap().builds[0];
        assert_eq!(x.gallery, [
            Shot { url: "https://i.imgur.com/a.jpg".into(), show: false },
            Shot { url: "https://raw.githubusercontent.com/a/b/c.png".into(), show: true }
        ]);
        assert_eq!(x.body, "ab\nc");
        assert!(parse_builds(br#"{"builds":{}}"#).is_none());
    }

    #[test]
    fn mod_versions_from_fixture() {
        let m = parse_mods(MODS).unwrap();
        let sprint = &m["sprint-indoors-hotel-fast-travel"];
        assert_eq!(sprint[0].version, "v1.0.1");
        assert!(sprint[0].url.as_deref().unwrap().starts_with("https://gitlab.com/"));
        assert!(sprint[1].ports.contains(&"vodka".to_string()));
        assert!(m["gta-vi-achievements"].windows(2).all(|w| w[0].published >= w[1].published));
        assert!(!m.contains_key("causeway-bank"), "no releases, no entry");
        let raw = br#"{"mods":[{"id":"a","releases":[{"version":"v1","channel":"nightly","externalUrl":"https://evil.example/x",
            "ports":["vodka","../x"],"publishedAt":5000}]}]}"#;
        let a = &parse_mods(raw).unwrap()["a"][0];
        assert_eq!((a.channel.as_str(), a.url.as_deref(), a.ports.clone(), a.published), ("release", None, vec!["vodka".to_string()], Some(5)));
    }

    #[tokio::test]
    async fn switched_off_lab_makes_no_request() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let client = cache::client(std::time::Duration::from_secs(5), true);
        let m = server.mock("GET", "/api/lab/builds").with_body(BUILDS).expect(1).create_async().await;
        let base = format!("{}/api/lab/", server.url());
        let off = get(&client, dir.path(), &base, false, "builds", 60, 1 << 20, |_| true).await.ok().unwrap();
        assert!(off.is_none());
        let on = get(&client, dir.path(), &base, true, "builds", 60, 1 << 20, |b| parse_builds(b).is_some()).await.ok().unwrap();
        assert!(on.is_some());
        // Within 15 minutes the cache answers, even though the caller asked for 60 s.
        get(&client, dir.path(), &base, true, "builds", 60, 1 << 20, |_| true).await.ok().unwrap();
        m.assert_async().await;
    }

    #[tokio::test]
    async fn stats_404_is_cached_as_no_data() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let client = cache::client(std::time::Duration::from_secs(5), true);
        let m = server.mock("GET", "/api/lab/stats/x").with_status(404).with_body(STATS_404).expect(1).create_async().await;
        let base = format!("{}/api/lab/", server.url());
        for _ in 0..2 {
            let got = get(&client, dir.path(), &base, true, "stats/x", 1800, 1 << 20, |b| parse_stats(b).is_some()).await.ok().unwrap().unwrap();
            assert_eq!(parse_stats(&got.body), Some(None));
        }
        m.assert_async().await;
    }
}
