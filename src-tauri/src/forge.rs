use serde_json::Value;
use std::path::Path;

use crate::cache;
use crate::github::{self, Asset, GitHub, Release};
use crate::mods::Entry;
use crate::resolve::{self, PickedAsset};

/// Release list of a mod on GitLab or Codeberg (both answer without login).
pub fn releases_url(host: &str, repo: &str) -> Option<String> {
    match host {
        "gitlab.com" => Some(format!("https://gitlab.com/api/v4/projects/{}/releases?per_page=20", repo.replace('/', "%2F"))),
        "codeberg.org" => Some(format!("https://codeberg.org/api/v1/repos/{repo}/releases?limit=20")),
        _ => None,
    }
}

fn https(url: &str) -> bool {
    url.starts_with("https://") && !url.contains(|c: char| c.is_whitespace() || c.is_control())
}

// GitLab keeps files as release links; an upcoming release counts as a test version.
fn gitlab(v: &Value) -> Option<Release> {
    let s = |key: &str| v.get(key).and_then(Value::as_str).map(String::from);
    let links = v.get("assets")?.get("links")?.as_array()?;
    Some(Release {
        tag_name: s("tag_name")?,
        name: s("name"),
        body: s("description"),
        draft: false,
        prerelease: v.get("upcoming_release").and_then(Value::as_bool).unwrap_or(false),
        published_at: s("released_at"),
        assets: links
            .iter()
            .filter_map(|l| {
                let name = l.get("name")?.as_str()?.to_string();
                let url = l.get("direct_asset_url").or_else(|| l.get("url"))?.as_str()?.to_string();
                https(&url).then_some(Asset { name, browser_download_url: url, size: 0, digest: None })
            })
            .collect(),
    })
}

/// Releases in GitHub's shape: Gitea/Forgejo (Codeberg) already uses it, GitLab is mapped.
pub fn parse(host: &str, bytes: &[u8]) -> Option<Vec<Release>> {
    let mut list: Vec<Release> = match host {
        "gitlab.com" => serde_json::from_slice::<Vec<Value>>(bytes).ok()?.iter().filter_map(gitlab).collect(),
        "codeberg.org" => serde_json::from_slice(bytes).ok()?,
        _ => return None,
    };
    for r in &mut list {
        r.assets.retain(|a| https(&a.browser_download_url));
    }
    Some(list)
}

/// Same rules as a GitHub mod: newest stable release, the one file the manifest names, size and
/// SHA-256 when the author publishes them.
pub async fn pick(http: &reqwest::Client, dir: &Path, gh: &GitHub, entry: &Entry, host: &str, url: &str) -> Result<(String, PickedAsset), String> {
    let fetched = cache::fetch(http, dir, url, 10 * 60, false, 4 << 20, |b| parse(host, b).is_some())
        .await
        .map_err(|_| tr!("Não foi possível consultar as versões no {host}.", host = host))?;
    let releases = parse(host, &fetched.body).ok_or_else(|| tr!("Dados guardados inválidos."))?;
    let release = github::best(&releases, &entry.tag_prefix, entry.stable_only).stable.ok_or_else(|| tr!("Este mod ainda não tem versão publicada."))?;
    let port = entry.as_port();
    let (_, variant) = port.variant(crate::portwatch::Vendor::Unknown).ok_or_else(|| tr!("Mod inválido."))?;
    let asset = github::pick_asset(&release.assets, variant, &release.tag_name, &entry.tag_prefix)?;
    let sha256 = resolve::checksum(gh, &release.assets, &asset.name, asset.digest.as_deref()).await;
    Ok((
        release.tag_name.clone(),
        PickedAsset { name: asset.name.clone(), url: asset.browser_download_url.clone(), size: Some(asset.size).filter(|s| *s > 0), sha256 },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GITLAB: &[u8] = include_bytes!("../tests/fixtures/gitlab-worldsmith-releases.json");
    const CODEBERG: &[u8] = include_bytes!("../tests/fixtures/codeberg-releases.json");

    fn entry(host: &str, asset: &str) -> Entry {
        serde_json::from_value(serde_json::json!({"id": "m", "repo": "a/b", "asset": asset, "host": host})).unwrap()
    }

    #[test]
    fn urls() {
        assert_eq!(
            releases_url("gitlab.com", "WorldSmithVI/WorldSmithTrainerVI").as_deref(),
            Some("https://gitlab.com/api/v4/projects/WorldSmithVI%2FWorldSmithTrainerVI/releases?per_page=20")
        );
        assert_eq!(releases_url("codeberg.org", "a/b").as_deref(), Some("https://codeberg.org/api/v1/repos/a/b/releases?limit=20"));
        assert_eq!(releases_url("github.com", "a/b"), None);
    }

    #[test]
    fn gitlab_fixture() {
        let list = parse("gitlab.com", GITLAB).unwrap();
        assert_eq!(list[0].tag_name, "v2026.12.17");
        assert!(list[0].assets.iter().any(|a| a.name == "worldsmith.asi" && a.browser_download_url.ends_with("/downloads/worldsmith.asi")));
        let best = github::best(&list, "", false).stable.unwrap();
        let e = entry("gitlab.com", "worldsmith.asi");
        let port = e.as_port();
        let (_, variant) = port.variant(crate::portwatch::Vendor::Unknown).unwrap();
        assert_eq!(github::pick_asset(&best.assets, variant, &best.tag_name, "").unwrap().name, "worldsmith.asi");
        assert!(parse("gitlab.com", b"{}").is_none());
    }

    #[test]
    fn codeberg_fixture() {
        let list = parse("codeberg.org", CODEBERG).unwrap();
        let best = github::best(&list, "", false);
        assert_eq!(best.stable.unwrap().tag_name, "v1.1.0");
        assert_eq!(best.stable.unwrap().assets[0].size, 204800);
        assert!(parse("codefloe.com", CODEBERG).is_none());
    }

    #[tokio::test]
    async fn picks_file_and_checksum_from_mocked_forge() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let sha = "a".repeat(64);
        let list = format!(
            r#"[{{"tag_name":"v2","released_at":"2026-12-17T00:00:00Z","upcoming_release":false,"assets":{{"links":[
              {{"name":"mod.asi","direct_asset_url":"{0}/mod.asi"}},{{"name":"SHA256SUMS.txt","direct_asset_url":"{0}/sums"}},
              {{"name":"plain.asi","direct_asset_url":"http://insecure/plain.asi"}}]}}}},
              {{"tag_name":"v3","upcoming_release":true,"assets":{{"links":[]}}}}]"#,
            server.url().replace("http://", "https://")
        );
        let m = server.mock("GET", "/releases").with_body(list).expect(1).create_async().await;
        let gh = GitHub::new(&server.url(), &server.url(), dir.path().join("gh"));
        let http = cache::client(std::time::Duration::from_secs(5), true);
        let url = format!("{}/releases", server.url());
        let e = entry("gitlab.com", "mod.asi");
        // The mock server speaks plain HTTP, so the SHA256SUMS fetch fails and the file stays unverified.
        let (tag, asset) = pick(&http, dir.path(), &gh, &e, "gitlab.com", &url).await.unwrap();
        assert_eq!((tag.as_str(), asset.name.as_str(), asset.size, asset.sha256), ("v2", "mod.asi", None, None));
        let missing = pick(&http, dir.path(), &gh, &entry("gitlab.com", "plain.asi"), "gitlab.com", &url).await;
        assert!(missing.is_err(), "http links are dropped");
        m.assert_async().await;
        assert_eq!(github::sha_from_sums(&format!("{sha}  mod.asi"), "mod.asi"), Some(sha));
    }
}
