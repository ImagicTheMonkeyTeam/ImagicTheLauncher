use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::Mutex;
use std::time::Duration;

use crate::cache;
use crate::config;
use crate::manifest::Variant;

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub digest: Option<String>,
}

pub fn strip<'a>(tag: &'a str, prefix: &str) -> &'a str {
    let rest = tag.strip_prefix(prefix).unwrap_or(tag);
    rest.strip_prefix(['v', 'V']).unwrap_or(rest)
}

pub fn version_numbers(tag: &str, prefix: &str) -> Option<Vec<u64>> {
    let mut numbers = Vec::new();
    for part in strip(tag, prefix).split('.') {
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            break;
        }
        numbers.push(digits.parse().ok()?);
        if digits.len() != part.len() {
            break;
        }
    }
    (!numbers.is_empty()).then_some(numbers)
}

/// The author switched numbering (dates like `v2026.12.11.02`, then `v3.0`): the numbers no longer
/// say which is newer, so the publish date does, for the whole list (one total order).
pub fn mixed_schemes(releases: &[Release], prefix: &str) -> bool {
    let dates: Vec<bool> = releases.iter().filter(|r| r.tag_name.starts_with(prefix)).filter_map(|r| version_numbers(&r.tag_name, prefix)).map(|v| v[0] >= 1000).collect();
    dates.contains(&true) && dates.contains(&false)
}

pub fn compare(a: &Release, b: &Release, prefix: &str, by_date: bool) -> Ordering {
    let by_version = match (version_numbers(&a.tag_name, prefix), version_numbers(&b.tag_name, prefix)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => Ordering::Equal,
    };
    let published = a.published_at.cmp(&b.published_at);
    if by_date { published.then(by_version) } else { by_version.then(published) }
}

// Authors publish "-test" tags without the prerelease flag, so the tag text counts too.
pub fn is_test(tag: &str, prerelease: bool) -> bool {
    prerelease
        || tag.to_ascii_lowercase().split(['-', '_', '.']).skip(1).any(|word| {
            ["test", "pre", "rc", "beta", "alpha"]
                .iter()
                .any(|w| word.strip_prefix(w).is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit())))
        })
}

pub struct Best<'a> {
    pub stable: Option<&'a Release>,
    pub any: Option<&'a Release>,
}

pub fn best<'a>(releases: &'a [Release], prefix: &str, stable_only: bool) -> Best<'a> {
    let candidates = || releases.iter().filter(|r| !r.draft && r.tag_name.starts_with(prefix));
    let by_date = mixed_schemes(releases, prefix);
    let stable = candidates()
        .filter(|r| !is_test(&r.tag_name, r.prerelease) && !(stable_only && r.assets.is_empty()))
        .max_by(|a, b| compare(a, b, prefix, by_date));
    Best { stable, any: candidates().max_by(|a, b| compare(a, b, prefix, by_date)) }
}

fn is_source(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("source") || n.contains("-src") || n.contains("_src")
}

fn is_installable(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".zip", ".exe", ".dll", ".asi"].iter().any(|e| n.ends_with(e))
}

pub fn pattern(variant: &Variant, tag: &str, prefix: &str) -> String {
    variant.asset.replace("{version}", strip(tag, prefix))
}

pub fn pick_asset<'a>(assets: &'a [Asset], variant: &Variant, tag: &str, prefix: &str) -> Result<&'a Asset, String> {
    let wanted = pattern(variant, tag, prefix).to_ascii_lowercase();
    let installable: Vec<&Asset> = assets.iter().filter(|a| is_installable(&a.name)).collect();
    let binaries: Vec<&Asset> = installable.iter().copied().filter(|a| !is_source(&a.name)).collect();
    let pool = if binaries.is_empty() { installable } else { binaries };
    let lower = |a: &Asset| a.name.to_ascii_lowercase();
    // A partial pattern ("win64.zip") takes the shortest name that has it, not whichever was uploaded
    // first: "x-win64.zip" wins over "x-debug-win64.zip".
    let found = pool
        .iter()
        .find(|a| lower(a) == wanted)
        .or_else(|| pool.iter().filter(|a| lower(a).contains(&wanted)).min_by_key(|a| a.name.len()));
    if let Some(a) = found {
        return Ok(a);
    }
    if variant.required {
        return Err(tr!("A versão {tag} não tem o pacote para a sua placa.", tag = tag));
    }
    let installer = |a: &Asset| ["setup", "install"].iter().any(|w| lower(a).contains(w));
    pool.iter()
        .find(|a| lower(a).ends_with(".zip"))
        .or_else(|| pool.iter().find(|a| lower(a).ends_with(".exe") && !installer(a)))
        .copied()
        .ok_or_else(|| tr!("Nenhum .zip ou .exe do port na versão {tag}.", tag = tag))
}

fn hex64(t: &str) -> bool {
    t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn sha_from_digest(digest: Option<&str>) -> Option<String> {
    digest?.strip_prefix("sha256:").filter(|h| hex64(h)).map(str::to_ascii_lowercase)
}

pub fn sha_from_sums(text: &str, name: &str) -> Option<String> {
    let lines: Vec<Vec<&str>> = text.lines().map(|l| l.split_whitespace().collect()).collect();
    let named = lines
        .iter()
        .find(|tokens| tokens.iter().any(|t| t.trim_start_matches('*').eq_ignore_ascii_case(name)));
    let found = match named {
        Some(tokens) => tokens.iter().find(|t| hex64(t)).copied(),
        // A lone hash counts only on a line without a file name (`<name>.sha256` files): a line that
        // names another file is that file's hash, never ours.
        None => {
            let bare: Vec<&str> = lines.iter().filter(|t| t.len() == 1 && hex64(t[0])).map(|t| t[0]).collect();
            (bare.len() == 1).then(|| bare[0])
        }
    };
    found.map(str::to_ascii_lowercase)
}

pub fn sums_asset<'a>(assets: &'a [Asset], name: &str) -> Option<&'a Asset> {
    let sidecar = format!("{name}.sha256").to_ascii_lowercase();
    assets.iter().find(|a| a.name.to_ascii_lowercase() == sidecar).or_else(|| {
        assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.contains("sha256sums") && !n.ends_with(".sig")
        })
    })
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RepoStatus {
    Ok,
    Renamed { to: String },
    Gone { code: u16 },
    Unknown,
}

pub enum Api {
    Ok { body: Vec<u8>, stale: bool },
    Gone(u16),
    Unavailable { reset: Option<u64> },
}

pub struct GitHub {
    api_client: reqwest::Client,
    web_client: reqwest::Client,
    pub api: String,
    pub web: String,
    dir: PathBuf,
    blocked_until: AtomicU64,
    statuses: Mutex<HashMap<String, (u64, RepoStatus)>>,
}

const STATUS_TTL: u64 = 30 * 60;
const MAX_BODY: usize = 16 << 20;

impl GitHub {
    pub fn new(api: &str, web: &str, dir: PathBuf) -> Self {
        Self {
            api_client: cache::client(Duration::from_secs(30), true),
            web_client: cache::client(Duration::from_secs(20), false),
            api: api.into(),
            web: web.into(),
            dir,
            blocked_until: AtomicU64::new(0),
            statuses: Mutex::new(HashMap::new()),
        }
    }

    pub fn rate_limited_until(&self) -> Option<u64> {
        Some(self.blocked_until.load(AtomicOrdering::Relaxed)).filter(|t| *t > config::now())
    }

    pub async fn repo_status(&self, repo: &str) -> RepoStatus {
        if let Some((at, status)) = self.statuses.lock().unwrap().get(repo) {
            if config::now().saturating_sub(*at) < STATUS_TTL {
                return status.clone();
            }
        }
        let status = match self.web_client.head(format!("{}/{repo}", self.web)).send().await {
            Err(_) => RepoStatus::Unknown,
            Ok(r) => match r.status().as_u16() {
                200..=299 => RepoStatus::Ok,
                301 | 302 | 307 | 308 => {
                    let to = cache::header(&r, "location")
                        .and_then(|l| l.rsplit("github.com/").next().map(|p| p.trim_end_matches('/').to_string()))
                        .filter(|p| crate::manifest::valid_repo(p));
                    match to {
                        Some(to) if !to.eq_ignore_ascii_case(repo) => RepoStatus::Renamed { to },
                        _ => RepoStatus::Ok,
                    }
                }
                code @ (404 | 410 | 451) => RepoStatus::Gone { code },
                _ => RepoStatus::Unknown,
            },
        };
        if status != RepoStatus::Unknown {
            self.statuses.lock().unwrap().insert(repo.into(), (config::now(), status.clone()));
        }
        status
    }

    pub async fn latest_tag_web(&self, repo: &str) -> Option<String> {
        let r = self.web_client.get(format!("{}/{repo}/releases/latest", self.web)).send().await.ok()?;
        let location = cache::header(&r, "location")?;
        let tag = location.split("/releases/tag/").nth(1)?;
        Some(percent_decode(tag)).filter(|t| !t.is_empty())
    }

    pub async fn exists(&self, url: &str) -> Option<bool> {
        let r = self.web_client.head(url).send().await.ok()?;
        match r.status().as_u16() {
            200..=299 | 301 | 302 | 303 | 307 | 308 => Some(true),
            404 | 410 => Some(false),
            _ => None,
        }
    }

    pub async fn small_text(&self, url: &str) -> Option<String> {
        let r = self.api_client.get(url).send().await.ok()?;
        if !r.status().is_success() || r.content_length().unwrap_or(0) > 65536 {
            return None;
        }
        let bytes = r.bytes().await.ok()?;
        (bytes.len() <= 65536).then(|| String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn forget(&self, url: &str) {
        cache::remove(&self.dir, url);
    }

    pub fn cached(&self, url: &str) -> Option<Vec<u8>> {
        cache::read(&self.dir, url).map(|e| e.body)
    }

    pub async fn get(&self, url: &str, max_age: u64) -> Api {
        let cached = cache::read(&self.dir, url);
        if let Some(entry) = cached.as_ref().filter(|e| e.age() < max_age) {
            return Api::Ok { body: entry.body.clone(), stale: false };
        }
        let fallback = |reset: Option<u64>| match &cached {
            Some(e) => Api::Ok { body: e.body.clone(), stale: true },
            None => Api::Unavailable { reset },
        };
        if let Some(until) = self.rate_limited_until() {
            return fallback(Some(until));
        }
        let mut request = self.api_client.get(url).header("Accept", "application/vnd.github+json");
        if let Some(etag) = cached.as_ref().and_then(|e| e.meta.etag.clone()) {
            request = request.header("If-None-Match", etag);
        }
        let Ok(response) = request.send().await else { return fallback(None) };
        let status = response.status().as_u16();
        let limited = status == 429
            || (status == 403 && cache::header(&response, "x-ratelimit-remaining").as_deref() == Some("0"));
        if limited {
            let now = config::now();
            let reset = cache::header(&response, "x-ratelimit-reset").and_then(|r| r.parse::<u64>().ok());
            let until = reset.map(|r| r.clamp(now + 1, now + 3600)).unwrap_or(now + 600);
            self.blocked_until.store(until, AtomicOrdering::Relaxed);
            return fallback(Some(until));
        }
        match status {
            304 => match &cached {
                Some(e) => {
                    cache::touch(&self.dir, e);
                    Api::Ok { body: e.body.clone(), stale: false }
                }
                None => Api::Unavailable { reset: None },
            },
            200 => {
                let etag = cache::header(&response, "etag");
                match response.bytes().await {
                    Ok(body) if body.len() <= MAX_BODY && serde_json::from_slice::<serde_json::Value>(&body).is_ok() => {
                        cache::write(&self.dir, url, etag, &body);
                        Api::Ok { body: body.to_vec(), stale: false }
                    }
                    _ => fallback(None),
                }
            }
            404 | 410 | 451 => {
                cache::remove(&self.dir, url);
                Api::Gone(status)
            }
            _ => fallback(None),
        }
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%' && i + 2 < bytes.len() + 1 && i + 3 <= bytes.len())
            .then(|| u8::from_str_radix(&s[i + 1..i + 3], 16).ok())
            .flatten();
        match hex {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
