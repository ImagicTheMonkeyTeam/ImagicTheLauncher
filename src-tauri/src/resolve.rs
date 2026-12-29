use serde::Serialize;

use crate::github::{self, Api, GitHub, Release, RepoStatus};
use crate::manifest::{Port, State};
use crate::portwatch::{clean, Vendor};

const LIST_AGE: u64 = 10 * 60;
const PAGE_AGE: u64 = 30 * 60;
const TAG_AGE: u64 = 6 * 3600;
const SAME_TAG_AGE: u64 = 6 * 3600;
const OWNER_AGE: u64 = 6 * 3600;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PickedAsset {
    pub name: String,
    pub url: String,
    pub size: Option<u64>,
    pub sha256: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Picked {
    pub tag: String,
    pub title: String,
    pub notes: Option<String>,
    pub published: Option<String>,
    pub test: bool,
    pub stale: bool,
    pub variant: String,
    pub asset: PickedAsset,
    /// Newest release, left out because it lacks the package the manifest names (renamed file).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Resolution {
    Ready(Box<Picked>),
    Unavailable { code: u16, reason: String },
    NoRelease,
    NoAsset { message: String },
    Offline { rate_limited_until: Option<u64> },
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct VersionItem {
    pub tag: String,
    pub published: Option<String>,
    pub test: bool,
}

pub fn gone_reason(code: u16) -> String {
    match code {
        451 => tr!("Indisponível: o repositório foi bloqueado (DMCA)."),
        _ => tr!("Indisponível: o autor removeu o repositório."),
    }
}

// Port outside our list: only the 451/404 check, no releases.
pub async fn gone(gh: &GitHub, repo: &str) -> Option<String> {
    match gh.repo_status(repo).await {
        RepoStatus::Gone { code } => Some(gone_reason(code)),
        _ => None,
    }
}

/// The repo in the API: by its numeric id when the manifest has it, so a repo recreated under the
/// same name by someone else is never read.
fn repo_api(gh: &GitHub, port: &Port) -> String {
    match port.repo_id {
        Some(id) => format!("{}/repositories/{id}", gh.api),
        None => format!("{}/repos/{}", gh.api, port.repo),
    }
}

fn list_url(gh: &GitHub, port: &Port, page: u32) -> String {
    let base = format!("{}/releases?per_page=100", repo_api(gh, port));
    if page > 1 { format!("{base}&page={page}") } else { base }
}

/// Tags as authors write them (`v1.2.0`, `engine-v0.6.0`, `release-3.4.20`); anything else (`/`, `%`,
/// `..`) could point the API at another path.
pub fn safe_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= 100 && !tag.contains("..") && tag.chars().all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
}

fn tag_url(gh: &GitHub, port: &Port, tag: &str) -> String {
    let encoded: String = tag.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("{}/releases/tags/{encoded}", repo_api(gh, port))
}

fn owner_changed() -> Resolution {
    Resolution::Unavailable { code: 409, reason: tr!("Indisponível: o repositório mudou de dono. Aguardando conferência da nossa lista.") }
}

/// The repo under the port's name is not the one the manifest pinned by id (account deleted and the
/// name taken, or the repo moved): unavailable until the list is checked by a person.
async fn owner_gate(gh: &GitHub, port: &Port) -> Option<Resolution> {
    let id = port.repo_id?;
    match gh.get(&format!("{}/repos/{}", gh.api, port.repo), OWNER_AGE).await {
        Api::Ok { body, .. } => (repo_id_of(&body) != Some(id)).then(owner_changed),
        Api::Gone(code) => Some(Resolution::Unavailable { code, reason: gone_reason(code) }),
        // Without an answer the releases are still read by id, never by name.
        Api::Unavailable { .. } => None,
    }
}

fn repo_id_of(body: &[u8]) -> Option<u64> {
    serde_json::from_slice::<serde_json::Value>(body).ok()?.get("id")?.as_u64()
}

fn parse(body: &[u8]) -> Vec<Release> {
    serde_json::from_slice(body).unwrap_or_default()
}

async fn status_gate(gh: &GitHub, port: &Port) -> Option<Resolution> {
    match port.state {
        State::Blocked => {
            return Some(Resolution::Unavailable { code: 0, reason: tr!("Indisponível: retirado do launcher.") })
        }
        State::NoRelease => return Some(Resolution::NoRelease),
        State::Ok => {}
    }
    match gh.repo_status(&port.repo).await {
        RepoStatus::Gone { code } => Some(Resolution::Unavailable { code, reason: gone_reason(code) }),
        RepoStatus::Renamed { to } => Some(Resolution::Unavailable {
            code: 301,
            reason: tr!("O repositório mudou para {to}. Aguardando conferência da nossa lista.", to = to),
        }),
        _ => owner_gate(gh, port).await,
    }
}

async fn releases(gh: &GitHub, port: &Port) -> Result<(Vec<Release>, bool), Resolution> {
    let url = list_url(gh, port, 1);
    let mut max_age = LIST_AGE;
    if let Some(cached) = gh.cached(&url) {
        match serde_json::from_slice::<Vec<Release>>(&cached) {
            Err(_) => gh.forget(&url),
            Ok(list) => {
                let cached_best = github::best(&list, &port.tag_prefix, port.stable_only).stable.map(|r| r.tag_name.clone());
                if cached_best.is_some() && port.tag_prefix.is_empty() {
                    if let Some(tag) = gh.latest_tag_web(&port.repo).await {
                        if cached_best.as_deref() == Some(tag.as_str()) {
                            // Same stable tag: the list can wait longer, but not forever (a file re-sent on
                            // the same tag and new pre-releases only show up in the list).
                            max_age = SAME_TAG_AGE;
                        }
                    }
                }
            }
        }
    }
    let (mut list, mut stale_any) = match gh.get(&url, max_age).await {
        Api::Ok { body, stale } => (parse(&body), stale),
        Api::Gone(code) => return Err(Resolution::Unavailable { code, reason: gone_reason(code) }),
        Api::Unavailable { reset } => return Err(Resolution::Offline { rate_limited_until: reset }),
    };
    if port.stable_only && list.len() >= 100 {
        for page in 2..=6 {
            if github::best(&list, &port.tag_prefix, true).stable.is_some() {
                break;
            }
            match gh.get(&list_url(gh, port, page), PAGE_AGE).await {
                Api::Ok { body, stale } => {
                    let more = parse(&body);
                    stale_any |= stale;
                    let done = more.len() < 100;
                    list.extend(more);
                    if done {
                        break;
                    }
                }
                _ => break,
            }
        }
    }
    Ok((list, stale_any))
}

/// Drops the cached release lists of a port, after a download that 404s or does not match: the
/// next try reads the author's current files.
pub fn forget(gh: &GitHub, port: &Port, tag: Option<&str>) {
    for page in 1..=6 {
        gh.forget(&list_url(gh, port, page));
    }
    if let Some(tag) = tag.filter(|t| safe_tag(t)) {
        gh.forget(&tag_url(gh, port, tag));
    }
}

pub(crate) async fn checksum(gh: &GitHub, assets: &[github::Asset], name: &str, digest: Option<&str>) -> Option<String> {
    if let Some(sha) = github::sha_from_digest(digest) {
        return Some(sha);
    }
    let sums = github::sums_asset(assets, name)?;
    github::sha_from_sums(&gh.small_text(&sums.browser_download_url).await?, name)
}

fn notes(release: &Release) -> Option<String> {
    release.body.as_ref().map(|b| b.chars().take(20000).collect()).filter(|b: &String| !b.trim().is_empty())
}

async fn picked(gh: &GitHub, port: &Port, vendor: Vendor, release: &Release, stale: bool) -> Resolution {
    picked_after(gh, port, vendor, release, stale, None).await
}

async fn picked_after(gh: &GitHub, port: &Port, vendor: Vendor, release: &Release, stale: bool, skipped: Option<String>) -> Resolution {
    let Some((key, variant)) = port.variant(vendor) else { return Resolution::NoRelease };
    match github::pick_asset(&release.assets, variant, &release.tag_name, &port.tag_prefix) {
        Err(message) => Resolution::NoAsset { message },
        Ok(asset) => Resolution::Ready(Box::new(Picked {
            tag: release.tag_name.clone(),
            title: clean(release.name.as_deref().unwrap_or(&release.tag_name), 120),
            notes: notes(release),
            published: release.published_at.clone(),
            test: github::is_test(&release.tag_name, release.prerelease),
            stale,
            variant: key.into(),
            asset: PickedAsset {
                name: asset.name.clone(),
                url: asset.browser_download_url.clone(),
                size: Some(asset.size).filter(|s| *s > 0),
                sha256: checksum(gh, &release.assets, &asset.name, asset.digest.as_deref()).await,
            },
            skipped,
        })),
    }
}

// Quota exhausted and nothing cached: the stable tag comes from the releases/latest redirect and
// the file from its fixed download URL, which only works when the manifest names the exact file.
async fn fixed_url(gh: &GitHub, port: &Port, vendor: Vendor, reset: Option<u64>) -> Resolution {
    let offline = Resolution::Offline { rate_limited_until: reset };
    let Some((key, variant)) = port.variant(vendor) else { return offline };
    if !port.tag_prefix.is_empty() || port.stable_only {
        return offline;
    }
    // The web addresses go by name only: a port pinned by id never takes this path (the name may have
    // a new owner since anything was cached).
    if port.repo_id.is_some() {
        return offline;
    }
    let Some(tag) = gh.latest_tag_web(&port.repo).await.filter(|t| safe_tag(t)) else { return offline };
    let name = github::pattern(variant, &tag, "");
    let lower = name.to_ascii_lowercase();
    if !(lower.ends_with(".zip") || lower.ends_with(".exe")) || name.contains(['/', '\\']) {
        return offline;
    }
    let base = format!("{}/{}/releases/download/{tag}", gh.web, port.repo);
    let url = format!("{base}/{name}");
    if gh.exists(&url).await != Some(true) {
        return offline;
    }
    let mut sha256 = None;
    for sums in [format!("{url}.sha256"), format!("{base}/SHA256SUMS.txt")] {
        if let Some(text) = gh.small_text(&sums).await {
            sha256 = github::sha_from_sums(&text, &name);
            if sha256.is_some() {
                break;
            }
        }
    }
    Resolution::Ready(Box::new(Picked {
        tag: tag.clone(),
        title: tag.clone(),
        notes: None,
        published: None,
        test: github::is_test(&tag, false),
        stale: true,
        variant: key.into(),
        asset: PickedAsset { name, url, size: None, sha256 },
        skipped: None,
    }))
}

pub async fn resolve(gh: &GitHub, port: &Port, vendor: Vendor, want: Option<&str>) -> Resolution {
    if want.is_some_and(|t| !safe_tag(t)) {
        return Resolution::NoAsset { message: tr!("Versão inválida.") };
    }
    if let Some(gate) = status_gate(gh, port).await {
        return gate;
    }
    let (list, stale) = match releases(gh, port).await {
        Ok(found) => found,
        Err(Resolution::Offline { rate_limited_until }) if want.is_none() => {
            return fixed_url(gh, port, vendor, rate_limited_until).await
        }
        Err(other) => return other,
    };
    if let Some(tag) = want {
        if let Some(release) = list.iter().find(|r| r.tag_name == tag && !r.draft) {
            return picked(gh, port, vendor, release, stale).await;
        }
        return match gh.get(&tag_url(gh, port, tag), TAG_AGE).await {
            Api::Ok { body, stale } => match serde_json::from_slice::<Release>(&body) {
                Ok(release) if !release.draft => picked(gh, port, vendor, &release, stale).await,
                _ => Resolution::NoRelease,
            },
            Api::Gone(_) => Resolution::NoAsset { message: tr!("A versão {tag} não existe mais na origem.", tag = tag) },
            Api::Unavailable { reset } => Resolution::Offline { rate_limited_until: reset },
        };
    }
    let best = github::best(&list, &port.tag_prefix, port.stable_only);
    let Some(newest) = best.stable.or(best.any) else { return Resolution::NoRelease };
    // The newest release lacks the package (the author renamed it): the newest one that has it.
    let has = |r: &&Release| port.variant(vendor).is_some_and(|(_, v)| github::pick_asset(&r.assets, v, &r.tag_name, &port.tag_prefix).is_ok());
    if has(&newest) {
        return picked(gh, port, vendor, newest, stale).await;
    }
    let by_date = github::mixed_schemes(&list, &port.tag_prefix);
    let mut older: Vec<&Release> = list.iter().filter(|r| !r.draft && r.tag_name.starts_with(&port.tag_prefix) && has(r)).collect();
    older.sort_by(|a, b| github::compare(b, a, &port.tag_prefix, by_date));
    let stable = |r: &&&Release| !github::is_test(&r.tag_name, r.prerelease);
    let fallback = if best.stable.is_some() { older.iter().find(stable) } else { older.first() };
    match fallback {
        Some(release) => picked_after(gh, port, vendor, release, stale, Some(newest.tag_name.clone())).await,
        None => picked(gh, port, vendor, newest, stale).await,
    }
}

pub async fn versions(gh: &GitHub, port: &Port, vendor: Vendor) -> Result<Vec<VersionItem>, Resolution> {
    if let Some(gate) = status_gate(gh, port).await {
        return Err(gate);
    }
    let (mut list, _) = releases(gh, port).await?;
    let variant = port.variant(vendor).map(|(_, v)| v.clone());
    list.retain(|r| {
        !r.draft
            && r.tag_name.starts_with(&port.tag_prefix)
            && variant.as_ref().is_none_or(|v| {
                !v.required || github::pick_asset(&r.assets, v, &r.tag_name, &port.tag_prefix).is_ok()
            })
    });
    let by_date = github::mixed_schemes(&list, &port.tag_prefix);
    list.sort_by(|a, b| github::compare(b, a, &port.tag_prefix, by_date));
    Ok(list
        .into_iter()
        .map(|r| VersionItem { test: github::is_test(&r.tag_name, r.prerelease), tag: r.tag_name, published: r.published_at })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;
    use mockito::{Matcher, Server};

    const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn port(json: &str) -> Port {
        let raw = format!(r#"{{"version":1,"ports":[{json}]}}"#);
        Manifest::parse(raw.as_bytes()).unwrap().ports.remove(0)
    }

    fn simple() -> Port {
        port(r#"{"id":"p","name":"P","repo":"a/p","variants":{"nvidia":{"asset":"p-nvidia.zip","required":true},"amd":{"asset":"p-amd.zip","required":true}}}"#)
    }

    fn release(tag: &str, pre: bool, date: &str, assets: &[&str]) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag, "name": tag, "body": "notas", "draft": false, "prerelease": pre, "published_at": date,
            "assets": assets.iter().map(|n| serde_json::json!({
                "name": n, "browser_download_url": format!("https://example.invalid/{n}"), "size": 10,
                "digest": format!("sha256:{SHA}")
            })).collect::<Vec<_>>()
        })
    }

    fn hub(server: &Server) -> (GitHub, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        (GitHub::new(&server.url(), &server.url(), dir.path().into()), dir)
    }

    #[test]
    fn versions_and_test_tags() {
        assert!(github::is_test("v2026.12.01.01-test", false));
        assert!(github::is_test("v0.3.1-test.46", false));
        assert!(github::is_test("v1.4.2-pre.3", false));
        assert!(github::is_test("v1.0_rc2", false));
        assert!(!github::is_test("v1.0.0", false));
        assert!(!github::is_test("presto-1.0", false));
        assert!(github::is_test("v1.0.0", true));
        assert_eq!(github::version_numbers("engine-v0.6.0", "engine-"), Some(vec![0, 6, 0]));
        assert!(github::version_numbers("2026.12.01", "") > github::version_numbers("2026.11.30.8", ""));
        assert_eq!(github::version_numbers("latest", ""), None);
    }

    #[test]
    fn best_respects_prefix_and_stability() {
        let list: Vec<Release> = serde_json::from_value(serde_json::json!([
            release("v1.0.0", false, "2026-01-01", &["x.zip"]),
            release("v1.1.0-pre.1", true, "2026-02-01", &["x.zip"]),
            release("engine-v9.0.0", true, "2026-03-01", &["e.zip"]),
            release("v1.0.1", false, "2026-01-05", &[]),
        ]))
        .unwrap();
        let b = github::best(&list, "", true);
        assert_eq!(b.stable.unwrap().tag_name, "v1.0.0");
        assert_eq!(github::best(&list, "", false).stable.unwrap().tag_name, "v1.0.1");
        assert_eq!(github::best(&list, "engine-", false).any.unwrap().tag_name, "engine-v9.0.0");
        assert!(github::best(&list, "engine-", false).stable.is_none());
        let yotikz: Vec<Release> = serde_json::from_value(serde_json::json!([
            release("v2026.12.11.02", false, "2026-12-11T10:00:00Z", &["x.zip"]),
            release("v2026.12.04.01", false, "2026-12-04T10:00:00Z", &["x.zip"]),
            release("v3.0", false, "2026-12-18T10:00:00Z", &["x.zip"]),
            release("v2.15", false, "2026-12-17T10:00:00Z", &["x.zip"]),
        ]))
        .unwrap();
        assert_eq!(github::best(&yotikz, "", false).stable.unwrap().tag_name, "v3.0", "dates then plain numbers: the newest published wins");
        assert!(!github::mixed_schemes(&list, ""));
    }

    /// D7: live names on 19/12/2026. The 0.7.0 test versions renamed the package; the stable 0.6.3
    /// keeps the old name, so the manifest pattern changes only when a stable 0.7.0 ships.
    #[test]
    fn larp_more_better_package_names() {
        let named = |names: &[&str]| -> Vec<github::Asset> {
            serde_json::from_value(serde_json::Value::Array(names.iter().map(|n| serde_json::json!({"name": n, "browser_download_url": "u", "size": 1})).collect())).unwrap()
        };
        let v = |asset: &str| crate::manifest::Variant { asset: asset.into(), required: true };
        let (today, next) = (v("larp-more-better-v{version}-universal.zip"), v("LarpMoreBetter-{version}.zip"));
        let stable = named(&["larp-more-better-v0.6.3-SHA256SUMS.txt", "larp-more-better-v0.6.3-universal.zip"]);
        let test = named(&["LarpMoreBetter-0.7.0-hotfix2-dropin.zip", "LarpMoreBetter-0.7.0-hotfix2.SHA256SUMS.txt", "LarpMoreBetter-0.7.0-hotfix2.zip"]);
        assert_eq!(github::pick_asset(&stable, &today, "v0.6.3", "").unwrap().name, "larp-more-better-v0.6.3-universal.zip");
        assert!(github::pick_asset(&test, &today, "v0.7.0-hotfix2", "").is_err());
        assert_eq!(github::pick_asset(&test, &next, "v0.7.0-hotfix2", "").unwrap().name, "LarpMoreBetter-0.7.0-hotfix2.zip", "exact name wins over -dropin");
        assert!(github::pick_asset(&stable, &next, "v0.6.3", "").is_err(), "the new pattern alone would lose the 0.6.x");
    }

    #[test]
    fn asset_rules() {
        let assets: Vec<github::Asset> = serde_json::from_value(serde_json::json!([
            {"name":"tool-source.zip","browser_download_url":"u1","size":1},
            {"name":"Setup.exe","browser_download_url":"u2","size":1},
            {"name":"tool-1.2-windows-x64.zip","browser_download_url":"u3","size":1}
        ]))
        .unwrap();
        let v = |asset: &str, required| crate::manifest::Variant { asset: asset.into(), required };
        assert_eq!(github::pick_asset(&assets, &v("tool-{version}-windows-x64.zip", true), "v1.2", "").unwrap().name, "tool-1.2-windows-x64.zip");
        assert_eq!(github::pick_asset(&assets, &v("windows-x64", true), "v1.2", "").unwrap().name, "tool-1.2-windows-x64.zip");
        assert_eq!(github::pick_asset(&assets, &v("nvidia", false), "v1.2", "").unwrap().name, "tool-1.2-windows-x64.zip", "the .zip, never Setup.exe");
        assert!(github::pick_asset(&assets[..2], &v("nvidia", false), "v1.2", "").is_err(), "an installer is not the port");
        let two: Vec<github::Asset> = serde_json::from_value(serde_json::json!([
            {"name":"tool-debug-windows-x64.zip","browser_download_url":"u4","size":1},
            {"name":"tool-windows-x64.zip","browser_download_url":"u5","size":1}
        ]))
        .unwrap();
        assert_eq!(github::pick_asset(&two, &v("windows-x64.zip", true), "v1.2", "").unwrap().name, "tool-windows-x64.zip");
        assert!(github::pick_asset(&assets, &v("nvidia", true), "v1.2", "").is_err());
        assert_eq!(github::sha_from_digest(Some(&format!("sha256:{}", SHA.to_uppercase()))).as_deref(), Some(SHA));
        assert_eq!(github::sha_from_digest(Some("md5:abc")), None);
        let sums = format!("{SHA}  other.zip\n{}  *tool.zip\n", "b".repeat(64));
        assert_eq!(github::sha_from_sums(&sums, "tool.zip"), Some("b".repeat(64)));
        assert_eq!(github::sha_from_sums(&format!("{SHA}\n"), "x.zip").as_deref(), Some(SHA));
        assert_eq!(github::sha_from_sums(&format!("{SHA}  vodka-nvidia.zip\n"), "vodka-amd.zip"), None, "another file's hash");
    }

    #[tokio::test]
    async fn blocked_and_removed_repos_are_unavailable() {
        let mut server = Server::new_async().await;
        let (gh, _dir) = hub(&server);
        server.mock("HEAD", "/a/p").with_status(451).create_async().await;
        let api = server.mock("GET", Matcher::Any).expect(0).create_async().await;
        let r = resolve(&gh, &simple(), Vendor::Nvidia, None).await;
        assert_eq!(r, Resolution::Unavailable { code: 451, reason: gone_reason(451) });
        api.assert_async().await;

        let mut server = Server::new_async().await;
        let (gh, _dir) = hub(&server);
        server.mock("HEAD", "/a/p").with_status(404).create_async().await;
        assert!(matches!(resolve(&gh, &simple(), Vendor::Nvidia, None).await, Resolution::Unavailable { code: 404, .. }));
    }

    #[tokio::test]
    async fn outside_ports_only_check_the_repo() {
        let mut server = Server::new_async().await;
        let (gh, _dir) = hub(&server);
        server.mock("HEAD", "/a/dmca").with_status(451).create_async().await;
        server.mock("HEAD", "/a/sumiu").with_status(404).create_async().await;
        server.mock("HEAD", "/a/ok").with_status(200).create_async().await;
        let api = server.mock("GET", Matcher::Any).expect(0).create_async().await;
        assert_eq!(gone(&gh, "a/dmca").await, Some(gone_reason(451)));
        assert_eq!(gone(&gh, "a/sumiu").await, Some(gone_reason(404)));
        assert_eq!(gone(&gh, "a/ok").await, None);
        api.assert_async().await;
    }

    #[tokio::test]
    async fn api_451_drops_cache() {
        let mut server = Server::new_async().await;
        let (gh, _dir) = hub(&server);
        server.mock("HEAD", "/a/p").with_status(200).create_async().await;
        server.mock("GET", "/a/p/releases/latest").with_status(500).create_async().await;
        server.mock("GET", "/repos/a/p/releases").match_query(Matcher::Any).with_status(451).create_async().await;
        let url = format!("{}/repos/a/p/releases?per_page=100", server.url());
        crate::cache::write(_dir.path(), &url, None, b"[]");
        let entry = crate::cache::read(_dir.path(), &url).unwrap();
        crate::cache::touch_at(_dir.path(), &entry, crate::config::now() - 3600);
        assert!(matches!(resolve(&gh, &simple(), Vendor::Nvidia, None).await, Resolution::Unavailable { code: 451, .. }));
        assert!(gh.cached(&url).is_none());
    }

    #[tokio::test]
    async fn picks_stable_release_and_vendor_asset() {
        let mut server = Server::new_async().await;
        let (gh, _dir) = hub(&server);
        server.mock("HEAD", "/a/p").with_status(200).create_async().await;
        let body = serde_json::json!([
            release("v1.1.0-pre.1", true, "2026-02-01", &["p-nvidia.zip", "p-amd.zip"]),
            release("v1.0.0", false, "2026-01-01", &["p-nvidia.zip", "p-amd.zip", "p-source.zip"]),
            release("v0.9.0", false, "2025-12-01", &["p-nvidia.zip"]),
        ]);
        server
            .mock("GET", "/repos/a/p/releases")
            .match_query(Matcher::UrlEncoded("per_page".into(), "100".into()))
            .with_header("etag", "\"e1\"")
            .with_body(body.to_string())
            .create_async()
            .await;
        let Resolution::Ready(p) = resolve(&gh, &simple(), Vendor::Amd, None).await else { panic!() };
        assert_eq!((p.tag.as_str(), p.asset.name.as_str(), p.variant.as_str()), ("v1.0.0", "p-amd.zip", "amd"));
        assert_eq!(p.asset.sha256.as_deref(), Some(SHA));
        assert!(!p.test);
        let versions = versions(&gh, &simple(), Vendor::Amd).await.unwrap();
        assert_eq!(versions.iter().map(|v| v.tag.as_str()).collect::<Vec<_>>(), ["v1.1.0-pre.1", "v1.0.0"]);
        assert!(versions[0].test);
        let Resolution::NoAsset { .. } = resolve(&gh, &simple(), Vendor::Amd, Some("v0.9.0")).await else { panic!() };
    }

    #[tokio::test]
    async fn rate_limit_falls_back_to_fixed_url_and_stops_asking() {
        let mut server = Server::new_async().await;
        let (gh, _dir) = hub(&server);
        let fixed = port(r#"{"id":"p","name":"P","repo":"a/p","variants":{"any":{"asset":"p-{version}.zip","required":true}}}"#);
        server.mock("HEAD", "/a/p").with_status(200).create_async().await;
        let api = server
            .mock("GET", "/repos/a/p/releases")
            .match_query(Matcher::Any)
            .with_status(403)
            .with_header("x-ratelimit-remaining", "0")
            .with_header("x-ratelimit-reset", &(crate::config::now() + 120).to_string())
            .expect(1)
            .create_async()
            .await;
        server
            .mock("GET", "/a/p/releases/latest")
            .with_status(302)
            .with_header("location", "https://github.com/a/p/releases/tag/v2.0")
            .create_async()
            .await;
        server.mock("HEAD", "/a/p/releases/download/v2.0/p-2.0.zip").with_status(302).create_async().await;
        server
            .mock("GET", "/a/p/releases/download/v2.0/p-2.0.zip.sha256")
            .with_body(format!("{SHA}  p-2.0.zip"))
            .create_async()
            .await;
        let Resolution::Ready(p) = resolve(&gh, &fixed, Vendor::Nvidia, None).await else { panic!() };
        assert_eq!(p.asset.url, format!("{}/a/p/releases/download/v2.0/p-2.0.zip", server.url()));
        assert_eq!((p.asset.size, p.asset.sha256.as_deref(), p.notes.as_deref()), (None, Some(SHA), None));
        assert!(gh.rate_limited_until().is_some());
        let again = resolve(&gh, &simple(), Vendor::Nvidia, None).await;
        assert!(matches!(again, Resolution::Offline { rate_limited_until: Some(_) }));
        api.assert_async().await;
    }

    #[tokio::test]
    async fn same_tag_list_is_read_again_after_6_hours_and_after_forget() {
        let mut server = Server::new_async().await;
        let (gh, dir) = hub(&server);
        let port = port(r#"{"id":"p","name":"P","repo":"a/p","variants":{"any":{"asset":"p.zip","required":true}}}"#);
        let list = |d: &str| format!(r#"[{{"tag_name":"v1","published_at":"2026-01-01","assets":[{{"name":"p.zip","browser_download_url":"https://x/p.zip","size":10,"digest":"sha256:{}"}}]}}]"#, d.repeat(64));
        let url = format!("{}/repos/a/p/releases?per_page=100", server.url());
        crate::cache::write(dir.path(), &url, None, list("a").as_bytes());
        let e = crate::cache::read(dir.path(), &url).unwrap();
        crate::cache::touch_at(dir.path(), &e, crate::config::now() - 86400 * 30);
        server.mock("HEAD", "/a/p").with_status(200).create_async().await;
        server.mock("GET", "/a/p/releases/latest").with_status(302).with_header("location", "https://github.com/a/p/releases/tag/v1").create_async().await;
        let api = server.mock("GET", "/repos/a/p/releases").match_query(Matcher::Any).with_body(list("b")).expect(1).create_async().await;
        let Resolution::Ready(p) = resolve(&gh, &port, Vendor::Nvidia, None).await else { panic!() };
        assert_eq!(p.asset.sha256.as_deref(), Some("b".repeat(64).as_str()), "a re-sent file on the same tag shows up");
        api.assert_async().await;
        forget(&gh, &port, Some("v1"));
        assert!(gh.cached(&url).is_none());
        crate::cache::write(dir.path(), &url, None, b"{\"url\":\"x\"}");
        let Resolution::Ready(_) = resolve(&gh, &port, Vendor::Nvidia, None).await else { panic!("a broken cached list is read again") };
    }

    #[tokio::test]
    async fn releases_come_from_the_pinned_repo_id_and_a_new_owner_is_refused() {
        let pinned = port(r#"{"id":"p","name":"P","repo":"a/p","repoId":7,"variants":{"any":{"asset":"p.zip","required":true}}}"#);
        let mut server = Server::new_async().await;
        let (gh, _dir) = hub(&server);
        server.mock("HEAD", "/a/p").with_status(200).create_async().await;
        server.mock("GET", "/a/p/releases/latest").with_status(500).create_async().await;
        server.mock("GET", "/repos/a/p").with_body(r#"{"id":7,"full_name":"a/p"}"#).create_async().await;
        let by_name = server.mock("GET", "/repos/a/p/releases").match_query(Matcher::Any).expect(0).create_async().await;
        server
            .mock("GET", "/repositories/7/releases")
            .match_query(Matcher::Any)
            .with_body(serde_json::json!([release("v1.0", false, "2026-01-01", &["p.zip"])]).to_string())
            .create_async()
            .await;
        let Resolution::Ready(p) = resolve(&gh, &pinned, Vendor::Nvidia, None).await else { panic!("read by id") };
        assert_eq!(p.tag, "v1.0");
        by_name.assert_async().await;

        // The account was deleted and someone created a repo with the same name: another id.
        let mut server = Server::new_async().await;
        let (gh, _dir) = hub(&server);
        server.mock("HEAD", "/a/p").with_status(200).create_async().await;
        server.mock("GET", "/repos/a/p").with_body(r#"{"id":99,"full_name":"a/p"}"#).create_async().await;
        let releases = server.mock("GET", Matcher::Regex("releases".into())).expect(0).create_async().await;
        let r = resolve(&gh, &pinned, Vendor::Nvidia, None).await;
        assert!(matches!(&r, Resolution::Unavailable { reason, .. } if reason.contains("mudou de dono")), "{r:?}");
        let tagged = resolve(&gh, &pinned, Vendor::Nvidia, Some("v1.0")).await;
        assert!(matches!(tagged, Resolution::Unavailable { .. }));
        releases.assert_async().await;
    }

    #[tokio::test]
    async fn without_quota_a_port_pinned_by_id_never_downloads_by_name() {
        let pinned = port(r#"{"id":"p","name":"P","repo":"a/p","repoId":7,"variants":{"any":{"asset":"p-{version}.zip","required":true}}}"#);
        let mut server = Server::new_async().await;
        let (gh, dir) = hub(&server);
        // An old cached answer still says the name holds id 7; the name has a new owner since.
        let owner = format!("{}/repos/a/p", server.url());
        crate::cache::write(dir.path(), &owner, None, br#"{"id":7}"#);
        let e = crate::cache::read(dir.path(), &owner).unwrap();
        crate::cache::touch_at(dir.path(), &e, crate::config::now() - 86400 * 30);
        server.mock("HEAD", "/a/p").with_status(200).create_async().await;
        server
            .mock("GET", Matcher::Regex("^/(repos|repositories)/".into()))
            .with_status(403)
            .with_header("x-ratelimit-remaining", "0")
            .with_header("x-ratelimit-reset", &(crate::config::now() + 120).to_string())
            .create_async()
            .await;
        server.mock("GET", "/a/p/releases/latest").with_status(302).with_header("location", "https://github.com/a/p/releases/tag/v2.0").create_async().await;
        let by_name = server.mock("HEAD", Matcher::Regex("/releases/download/".into())).expect(0).create_async().await;
        let r = resolve(&gh, &pinned, Vendor::Nvidia, None).await;
        assert!(matches!(r, Resolution::Offline { .. }), "{r:?}");
        by_name.assert_async().await;
    }

    #[tokio::test]
    async fn newest_release_without_the_package_falls_back_to_the_one_that_has_it() {
        let mut server = Server::new_async().await;
        let (gh, _dir) = hub(&server);
        server.mock("HEAD", "/a/p").with_status(200).create_async().await;
        server.mock("GET", "/a/p/releases/latest").with_status(500).create_async().await;
        let body = serde_json::json!([
            release("v0.7.0", false, "2026-03-01", &["LarpMoreBetter-0.7.0.zip"]),
            release("v0.6.9-test.1", true, "2026-02-15", &["p-nvidia.zip"]),
            release("v0.6.0", false, "2026-02-01", &["p-nvidia.zip", "p-amd.zip"]),
        ]);
        server.mock("GET", "/repos/a/p/releases").match_query(Matcher::Any).with_body(body.to_string()).create_async().await;
        let Resolution::Ready(p) = resolve(&gh, &simple(), Vendor::Nvidia, None).await else { panic!("the older release has the package") };
        assert_eq!(p.tag, "v0.6.0", "the newest stable one that has it, not a test build");
        assert_eq!(serde_json::to_value(&p).unwrap()["skipped"], "v0.7.0", "the screen says which version was skipped");
    }

    #[tokio::test]
    async fn a_tag_that_is_not_a_tag_never_reaches_the_api() {
        let mut server = Server::new_async().await;
        let (gh, _dir) = hub(&server);
        server.mock("HEAD", "/a/p").with_status(200).create_async().await;
        server.mock("GET", "/repos/a/p/releases").match_query(Matcher::Any).with_body("[]").create_async().await;
        let other = server.mock("GET", Matcher::Regex("atacante".into())).expect(0).create_async().await;
        for tag in ["../../../../../repos/atacante/x/releases/tags/v1", "v1/../../atacante", "v1%2F..", "v1 x"] {
            let r = resolve(&gh, &simple(), Vendor::Nvidia, Some(tag)).await;
            assert_eq!(r, Resolution::NoAsset { message: "Versão inválida.".into() }, "{tag}");
        }
        other.assert_async().await;
    }

    #[tokio::test]
    async fn offline_with_cache_uses_cached_list() {
        let mut server = Server::new_async().await;
        let (gh, dir) = hub(&server);
        server.mock("HEAD", "/a/p").with_status(500).create_async().await;
        server.mock("GET", "/a/p/releases/latest").with_status(500).create_async().await;
        server.mock("GET", "/repos/a/p/releases").match_query(Matcher::Any).with_status(502).create_async().await;
        let url = format!("{}/repos/a/p/releases?per_page=100", server.url());
        let body = serde_json::json!([release("v3.0", false, "2026-01-01", &["p-nvidia.zip"])]);
        crate::cache::write(dir.path(), &url, None, body.to_string().as_bytes());
        let entry = crate::cache::read(dir.path(), &url).unwrap();
        crate::cache::touch_at(dir.path(), &entry, crate::config::now() - 3600);
        let Resolution::Ready(p) = resolve(&gh, &simple(), Vendor::Nvidia, None).await else { panic!() };
        assert_eq!(p.tag, "v3.0");
        assert!(p.stale);
    }
}
