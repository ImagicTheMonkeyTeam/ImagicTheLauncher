use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::config;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Meta {
    pub url: String,
    pub etag: Option<String>,
    pub saved: u64,
}

pub struct Entry {
    pub meta: Meta,
    pub body: Vec<u8>,
}

impl Entry {
    pub fn age(&self) -> u64 {
        config::now().saturating_sub(self.meta.saved)
    }
}

fn key(url: &str) -> String {
    hex::encode(&Sha256::digest(url.as_bytes())[..16])
}

fn paths(dir: &Path, url: &str) -> (PathBuf, PathBuf) {
    let k = key(url);
    (dir.join(format!("{k}.bin")), dir.join(format!("{k}.meta")))
}

pub fn atomic_write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // One temp file per write: two writers of the same entry (or its body and meta) never share it.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = PathBuf::from(format!("{}.{}-{n}.tmp", path.display(), std::process::id()));
    // Com espera: o antivírus que examina o arquivo antigo faz o Windows negar a troca por alguns instantes.
    let written = std::fs::write(&tmp, data).and_then(|_| crate::install::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

pub fn read(dir: &Path, url: &str) -> Option<Entry> {
    let (body, meta) = paths(dir, url);
    let meta: Meta = serde_json::from_slice(&std::fs::read(meta).ok()?).ok()?;
    (meta.url == url).then_some(())?;
    Some(Entry { meta, body: std::fs::read(body).ok()? })
}

pub fn write(dir: &Path, url: &str, etag: Option<String>, body: &[u8]) {
    let (body_path, meta_path) = paths(dir, url);
    let meta = Meta { url: url.into(), etag, saved: config::now() };
    let _ = atomic_write(&body_path, body)
        .and_then(|_| atomic_write(&meta_path, &serde_json::to_vec(&meta).unwrap_or_default()));
}

pub fn touch(dir: &Path, entry: &Entry) {
    touch_at(dir, entry, config::now());
}

pub fn touch_at(dir: &Path, entry: &Entry, saved: u64) {
    let (_, meta_path) = paths(dir, &entry.meta.url);
    let meta = Meta { saved, ..entry.meta.clone() };
    let _ = atomic_write(&meta_path, &serde_json::to_vec(&meta).unwrap_or_default());
}

pub fn remove(dir: &Path, url: &str) {
    let (body, meta) = paths(dir, url);
    let _ = std::fs::remove_file(body);
    let _ = std::fs::remove_file(meta);
}

pub fn client(timeout: Duration, follow: bool) -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(config::user_agent())
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10))
        .redirect(if follow { redirects(5) } else { reqwest::redirect::Policy::none() })
        .build()
        .expect("http client")
}

/// Follows up to `max` redirects, never from https down to plain http (a network in the middle
/// could then swap the file).
pub fn redirects(max: usize) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if downgrade(attempt.url(), attempt.previous()) {
            attempt.error("redirecionamento para http recusado")
        } else if attempt.previous().len() > max {
            attempt.error("redirecionamentos demais")
        } else {
            attempt.follow()
        }
    })
}

fn downgrade(next: &reqwest::Url, previous: &[reqwest::Url]) -> bool {
    next.scheme() != "https" && previous.iter().any(|u| u.scheme() == "https")
}

#[derive(Serialize, Clone, Debug)]
pub struct Fetched {
    #[serde(skip)]
    pub body: Vec<u8>,
    pub saved: u64,
    pub stale: bool,
}

pub enum FetchError {
    Offline,
    Invalid,
}

// PortWatch runs on a 1 vCPU server: never ask it for the same file twice within 15 minutes, even on "reload".
pub fn min_gap(url: &str) -> u64 {
    match url {
        // Players online go stale fast; PortWatch itself renews this one every few seconds.
        config::SERVERS_LIVE_URL => 2 * 60,
        _ if url.starts_with(config::PORTWATCH_SITE) => 15 * 60,
        _ => 0,
    }
}

/// GET with an on-disk cache: fresh entries are reused, stale ones revalidated by ETag, and any
/// failure (network, bad status, invalid body) falls back to the last good copy.
pub async fn fetch(
    client: &reqwest::Client,
    dir: &Path,
    url: &str,
    ttl: u64,
    force: bool,
    max_bytes: usize,
    valid: impl Fn(&[u8]) -> bool,
) -> Result<Fetched, FetchError> {
    // A copy the caller's check refuses is no copy: never served, never revalidated by ETag.
    let cached = read(dir, url).filter(|e| valid(&e.body));
    if let Some(entry) = &cached {
        if (!force && entry.age() < ttl) || entry.age() < min_gap(url) {
            return Ok(Fetched { body: entry.body.clone(), saved: entry.meta.saved, stale: false });
        }
    }
    let stale = |error| match &cached {
        Some(entry) => Ok(Fetched { body: entry.body.clone(), saved: entry.meta.saved, stale: true }),
        None => Err(error),
    };
    let mut request = client.get(url);
    if let Some(etag) = cached.as_ref().and_then(|e| e.meta.etag.clone()) {
        request = request.header("If-None-Match", etag);
    }
    let Ok(response) = request.send().await else { return stale(FetchError::Offline) };
    if response.status() == reqwest::StatusCode::NOT_MODIFIED {
        if let Some(entry) = &cached {
            touch(dir, entry);
            return Ok(Fetched { body: entry.body.clone(), saved: config::now(), stale: false });
        }
    }
    // A 404 body still goes through `valid`: the Lab answers "no stats for that build" that way.
    if !response.status().is_success() && response.status() != reqwest::StatusCode::NOT_FOUND {
        return stale(FetchError::Offline);
    }
    if response.content_length().is_some_and(|n| n as usize > max_bytes) {
        return stale(FetchError::Invalid);
    }
    let etag = header(&response, "etag");
    let Ok(body) = response.bytes().await else { return stale(FetchError::Offline) };
    if body.len() > max_bytes || !valid(&body) {
        return stale(FetchError::Invalid);
    }
    write(dir, url, etag, &body);
    Ok(Fetched { body: body.to_vec(), saved: config::now(), stale: false })
}

/// The `revision` of one of our data files, when it carries a valid signature of our data key
/// (minisign, `sig` is the `.minisig` file) whose trusted comment names this `file` and this same
/// revision: a signature moved to another file, or to another revision, is refused.
pub fn verified(body: &[u8], sig: &[u8], file: &str) -> Option<u64> {
    let key = minisign_verify::PublicKey::from_base64(config::DATA_PUBLIC_KEY).ok()?;
    let sig = minisign_verify::Signature::decode(std::str::from_utf8(sig).ok()?).ok()?;
    key.verify(body, &sig, false).ok()?;
    let field = |name: &str| sig.trusted_comment().split('\t').find_map(|f| f.strip_prefix(name)).map(str::to_string);
    let revision = serde_json::from_slice::<serde_json::Value>(body).ok()?.get("revision")?.as_u64()?;
    (field("file:")? == file && field("version:")? == revision.to_string()).then_some(revision)
}

fn file_name(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or(url)
}

/// Highest revision of each data file ever accepted here: an older copy, even validly signed (a
/// list from before a port was blocked, served again), is never taken back.
fn floors(dir: &Path) -> std::collections::BTreeMap<String, u64> {
    std::fs::read(dir.join("revisoes-aceitas.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn raise_floor(dir: &Path, file: &str, revision: u64) {
    let mut all = floors(dir);
    if all.get(file).is_none_or(|r| *r < revision) {
        all.insert(file.into(), revision);
        let _ = atomic_write(&dir.join("revisoes-aceitas.json"), &serde_json::to_vec(&all).unwrap_or_default());
    }
}

const MAX_DATA: usize = 2 << 20;

pub struct Signed {
    pub got: Option<Fetched>,
    /// A copy (downloaded or cached) was refused for its signature or its revision.
    pub refused: bool,
}

/// `fetch` of one of our own data files, accepted only with `<url>.minisig` from our data key and a
/// revision at least `floor` (the built-in copy's) and at least the highest one accepted before.
/// A refused copy is never stored; the last good one (or none) stays. Read once more with `force`
/// when the signature and the file were caught in the middle of a publish.
pub async fn fetch_signed(client: &reqwest::Client, dir: &Path, url: &str, ttl: u64, force: bool, floor: u64, valid: impl Fn(&[u8]) -> bool) -> Signed {
    let file = file_name(url);
    let min = floor.max(floors(dir).get(file).copied().unwrap_or(0));
    let refused = std::sync::atomic::AtomicBool::new(false);
    let mut last = None;
    for again in if force { vec![true] } else { vec![false, true] } {
        let sig_ok = |b: &[u8]| std::str::from_utf8(b).ok().and_then(|t| minisign_verify::Signature::decode(t).ok()).is_some();
        let Ok(sig) = fetch(client, dir, &format!("{url}.minisig"), ttl, again, 4096, sig_ok).await else { break };
        let check = |b: &[u8]| {
            let ok = verified(b, &sig.body, file).is_some_and(|r| r >= min);
            if !ok {
                refused.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            ok && valid(b)
        };
        if let Ok(got) = fetch(client, dir, url, ttl, again, MAX_DATA, check).await {
            if let Some(r) = verified(&got.body, &sig.body, file) {
                raise_floor(dir, file, r);
            }
            if !got.stale {
                return Signed { got: Some(got), refused: false };
            }
            last = Some(got);
        }
    }
    Signed { got: last, refused: refused.load(std::sync::atomic::Ordering::Relaxed) }
}

/// The cached copy of one of our data files, only with its cached signature valid and its revision
/// not below `floor` nor below the highest one accepted.
pub fn read_signed(dir: &Path, url: &str, floor: u64) -> Option<Entry> {
    let file = file_name(url);
    let min = floor.max(floors(dir).get(file).copied().unwrap_or(0));
    let sig = read(dir, &format!("{url}.minisig"))?;
    read(dir, url).filter(|e| verified(&e.body, &sig.body, file).is_some_and(|r| r >= min))
}

pub fn header(response: &reqwest::Response, name: &str) -> Option<String> {
    response.headers().get(name).and_then(|v| v.to_str().ok()).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn revalidates_with_etag_and_falls_back_when_offline() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let url = format!("{}/data.json", server.url());
        let client = client(Duration::from_secs(5), true);

        let first = server.mock("GET", "/data.json").with_header("etag", "\"v1\"").with_body("{\"a\":1}").create_async().await;
        let got = fetch(&client, dir.path(), &url, 0, false, 1024, |_| true).await.ok().unwrap();
        assert_eq!(got.body, b"{\"a\":1}");
        first.remove_async().await;

        let not_modified = server
            .mock("GET", "/data.json")
            .match_header("if-none-match", "\"v1\"")
            .with_status(304)
            .create_async()
            .await;
        let got = fetch(&client, dir.path(), &url, 0, false, 1024, |_| true).await.ok().unwrap();
        assert!(!got.stale);
        assert_eq!(got.body, b"{\"a\":1}");
        not_modified.assert_async().await;
        not_modified.remove_async().await;

        server.mock("GET", "/data.json").with_status(500).create_async().await;
        let got = fetch(&client, dir.path(), &url, 0, false, 1024, |_| true).await.ok().unwrap();
        assert!(got.stale);
    }

    #[tokio::test]
    async fn portwatch_reload_within_15_min_uses_cache() {
        let dir = tempfile::tempdir().unwrap();
        let url = config::TRACKER_URL;
        write(dir.path(), url, Some("\"e\"".into()), b"cached");
        // No server: a network call here would fail and come back stale.
        let got = fetch(&client(Duration::from_secs(1), true), dir.path(), url, 0, true, 1024, |_| true).await.ok().unwrap();
        assert!(!got.stale);
        assert_eq!(got.body, b"cached");
        assert_eq!(min_gap(config::PORTWATCH_URL), 900);
        assert_eq!(min_gap("https://api.github.com/x"), 0);
    }

    #[tokio::test]
    async fn sends_our_user_agent() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let ua = config::user_agent();
        assert_eq!(ua, format!("ImagicTheLauncher/{}", env!("CARGO_PKG_VERSION")));
        let m = server.mock("GET", "/ua").match_header("user-agent", ua.as_str()).with_body("ok").create_async().await;
        let url = format!("{}/ua", server.url());
        fetch(&client(Duration::from_secs(5), true), dir.path(), &url, 0, true, 64, |_| true).await.ok().unwrap();
        m.assert_async().await;
        let d = server.mock("GET", "/dl").match_header("user-agent", ua.as_str()).with_body("x").create_async().await;
        crate::install::download_client().get(format!("{}/dl", server.url())).send().await.unwrap();
        d.assert_async().await;
    }

    #[test]
    fn webview_uses_our_user_agent_too() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["app"]["windows"][0]["userAgent"].as_str(), Some(config::user_agent().as_str()));
        assert_eq!(conf["version"].as_str(), Some(config::VERSION));
    }

    const MANIFEST: &[u8] = include_bytes!("../../data/manifest.json");
    const MANIFEST_SIG: &[u8] = include_bytes!("../../data/manifest.json.minisig");
    const NEWS: &[u8] = include_bytes!("../../data/news.json");
    const NEWS_SIG: &[u8] = include_bytes!("../../data/news.json.minisig");
    // Signed with the data key at revision 2026121801, older than the built-in list.
    const OLD: &[u8] = include_bytes!("../tests/fixtures/manifest-antigo.json");
    const OLD_SIG: &[u8] = include_bytes!("../tests/fixtures/manifest-antigo.json.minisig");

    fn revision(body: &[u8]) -> u64 {
        serde_json::from_slice::<serde_json::Value>(body).unwrap()["revision"].as_u64().unwrap()
    }

    #[test]
    fn published_data_files_carry_our_signature() {
        assert_eq!(verified(MANIFEST, MANIFEST_SIG, "manifest.json"), Some(revision(MANIFEST)), "run scripts/assinar-dados.ps1 after editing data/manifest.json");
        assert_eq!(verified(NEWS, NEWS_SIG, "news.json"), Some(revision(NEWS)), "run scripts/assinar-dados.ps1 after editing data/news.json");
        let mut tampered = MANIFEST.to_vec();
        tampered[10] ^= 1;
        assert_eq!(verified(&tampered, MANIFEST_SIG, "manifest.json"), None);
        assert_eq!(verified(NEWS, MANIFEST_SIG, "news.json"), None, "a signature is for one file");
        assert_eq!(verified(NEWS, NEWS_SIG, "manifest.json"), None, "news.json and its signature served as the manifest");
        assert_eq!(verified(MANIFEST, b"untrusted comment: x\nRWQ\n", "manifest.json"), None);
        assert_eq!(verified(OLD, OLD_SIG, "manifest-antigo.json"), Some(2026121801));
    }

    #[tokio::test]
    async fn an_unsigned_tampered_swapped_or_older_manifest_never_replaces_the_good_copy() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let url = format!("{}/data/manifest.json", server.url());
        let http = client(Duration::from_secs(5), true);
        let sig = server.mock("GET", "/data/manifest.json.minisig").with_body(MANIFEST_SIG).create_async().await;
        let good = server.mock("GET", "/data/manifest.json").with_body(MANIFEST).create_async().await;
        let got = fetch_signed(&http, dir.path(), &url, 0, true, 0, |_| true).await;
        assert_eq!(got.got.unwrap().body, MANIFEST);
        good.remove_async().await;
        let mut evil = MANIFEST.to_vec();
        evil.extend_from_slice(b" ");
        let tampered = server.mock("GET", "/data/manifest.json").with_body(evil).create_async().await;
        let got = fetch_signed(&http, dir.path(), &url, 0, true, 0, |_| true).await;
        assert!(got.refused, "goes to the log");
        assert_eq!(got.got.unwrap().body, MANIFEST, "the last good copy stays");
        assert_eq!(read_signed(dir.path(), &url, 0).unwrap().body, MANIFEST);
        tampered.remove_async().await;
        sig.remove_async().await;

        // An older list, validly signed, served again (replay): refused, here and at the next start.
        let old_url = format!("{}/data/manifest-antigo.json", server.url());
        server.mock("GET", "/data/manifest-antigo.json").with_body(OLD).create_async().await;
        server.mock("GET", "/data/manifest-antigo.json.minisig").with_body(OLD_SIG).create_async().await;
        let fresh = tempfile::tempdir().unwrap();
        assert!(fetch_signed(&http, fresh.path(), &old_url, 0, true, 0, |_| true).await.got.is_some(), "the fixture itself is valid");
        raise_floor(fresh.path(), "manifest-antigo.json", 2026121802);
        let replay = fetch_signed(&http, fresh.path(), &old_url, 0, true, 0, |_| true).await;
        assert!(replay.refused && replay.got.is_none(), "below the highest revision accepted here");
        assert!(read_signed(fresh.path(), &old_url, 0).is_none());
        let other = tempfile::tempdir().unwrap();
        let below_built_in = fetch_signed(&http, other.path(), &old_url, 0, true, revision(MANIFEST), |_| true).await;
        assert!(below_built_in.got.is_none(), "below the built-in list");

        // news.json with its own valid signature, served as the manifest.
        server.mock("GET", "/data/manifest.json").with_body(NEWS).create_async().await;
        server.mock("GET", "/data/manifest.json.minisig").with_body(NEWS_SIG).create_async().await;
        let swapped = fetch_signed(&http, other.path(), &url, 0, true, 0, |_| true).await;
        assert!(swapped.got.is_none());

        server.mock("GET", "/data/x.json.minisig").with_status(404).create_async().await;
        server.mock("GET", "/data/x.json").with_body(MANIFEST).create_async().await;
        let got = fetch_signed(&http, other.path(), &format!("{}/data/x.json", server.url()), 0, true, 0, |_| true).await;
        assert!(got.got.is_none(), "no signature, no copy: the built-in list is used");
    }

    #[test]
    fn a_redirect_never_goes_from_https_to_http() {
        let url = |u: &str| reqwest::Url::parse(u).unwrap();
        assert!(downgrade(&url("http://cdn.example/x.asi"), &[url("https://gitlab.com/a/b/-/releases/x")]));
        assert!(!downgrade(&url("https://objects.githubusercontent.com/x"), &[url("https://github.com/a/b/releases/download/v1/x.zip")]));
        assert!(!downgrade(&url("http://127.0.0.1:1/x"), &[url("http://127.0.0.1:1/y")]), "plain http test servers keep working");
    }

    #[test]
    fn every_write_has_its_own_temp_file() {
        // Another writer's temp file (here a folder in the way) is never shared: with one fixed
        // `<entry>.tmp` two writers of the same entry swapped each other's body and meta.
        let dir = tempfile::tempdir().unwrap();
        let url = "https://api.github.com/repos/a/b/releases?per_page=100";
        let (body, meta) = paths(dir.path(), url);
        for p in [&body, &meta] {
            std::fs::create_dir_all(format!("{}.tmp", p.display())).unwrap();
        }
        write(dir.path(), url, Some("\"e\"".into()), b"[1]");
        let got = read(dir.path(), url).expect("written despite the other writer's temp file");
        assert_eq!((got.body.as_slice(), got.meta.url.as_str()), (&b"[1]"[..], url));
    }

    #[test]
    fn same_url_writers_never_mix_body_and_meta() {
        let dir = tempfile::tempdir().unwrap();
        let url = "https://api.github.com/repos/a/b/releases?per_page=100";
        let bar = std::sync::Arc::new(std::sync::Barrier::new(4));
        let writers: Vec<_> = (0..4)
            .map(|_| {
                let (d, b) = (dir.path().to_path_buf(), bar.clone());
                std::thread::spawn(move || {
                    b.wait();
                    for _ in 0..300 {
                        write(&d, url, Some("\"e\"".into()), b"[]");
                    }
                })
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }
        assert_eq!(read(dir.path(), url).unwrap().body, b"[]");
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "tmp")).collect();
        assert!(left.is_empty(), "no temp file left behind");
    }

    #[tokio::test]
    async fn cached_copy_refused_by_the_check_is_fetched_again() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let url = format!("{}/c", server.url());
        write(dir.path(), &url, Some("\"e\"".into()), b"{\"url\":\"broken\"}");
        let m = server.mock("GET", "/c").match_header("if-none-match", mockito::Matcher::Missing).with_body("[]").create_async().await;
        let got = fetch(&client(Duration::from_secs(5), true), dir.path(), &url, 3600, false, 64, |b| b.starts_with(b"[")).await.ok().unwrap();
        assert_eq!(got.body, b"[]");
        m.assert_async().await;
    }

    #[tokio::test]
    async fn invalid_body_keeps_previous_copy() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let url = format!("{}/x", server.url());
        let client = client(Duration::from_secs(5), true);
        write(dir.path(), &url, None, b"good");
        server.mock("GET", "/x").with_body("bad").create_async().await;
        let got = fetch(&client, dir.path(), &url, 0, true, 1024, |b| b == b"good").await.ok().unwrap();
        assert!(got.stale);
        assert_eq!(got.body, b"good");
        assert!(fetch(&client, tempfile::tempdir().unwrap().path(), &url, 0, true, 1024, |b| b == b"good")
            .await
            .is_err());
    }
}
