use std::time::Duration;

use crate::manifest::Port;
use crate::resolve::{Picked, PickedAsset};

// FasterMP (formerly SixM) comes from the project's official site.
pub const ID: &str = "fastermp";
pub const SITE: &str = "https://fastermp.app";
pub const ASSET: &str = "SixM-Windows-Launcher.zip";
pub const EXE: &str = "sixm-launcher.exe";
pub const SUBDIR: &str = "FasterMP";

/// Installed like a port: same download, SHA-256 check and ZIP extraction.
pub fn port() -> Port {
    Port { id: ID.into(), name: "6M".into(), exe: vec![EXE.into()], subdir: SUBDIR.into(), ..Default::default() }
}

pub fn update_url(site: &str) -> String {
    format!("{site}/downloads/update.json")
}

/// `update.json` is FasterMP's own update manifest: build number plus the official SHA-256 of sixm.dll.
pub fn build(bytes: &[u8]) -> Option<u64> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let sha = v.get("sha256")?.as_str()?;
    (sha.len() == 64 && sha.chars().all(|c| c.is_ascii_hexdigit())).then_some(())?;
    v.get("build")?.as_u64()
}

/// The version shown and recorded as installed.
pub fn tag(build: u64) -> String {
    format!("build {build}")
}

// No redirects: everything comes from the https address above or not at all.
pub fn client() -> reqwest::Client {
    crate::cache::client(Duration::from_secs(20), false)
}

pub fn download_client() -> reqwest::Client {
    crate::install::download_builder().redirect(reqwest::redirect::Policy::none()).build().expect("download client")
}

async fn small(http: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let offline = || tr!("Não foi possível conectar a fastermp.app. Verifique sua internet.");
    let response = http.get(url).send().await.map_err(|_| offline())?;
    if !response.status().is_success() {
        return Err(tr!("O site oficial do 6M respondeu HTTP {status}. Tente de novo mais tarde.", status = response.status().as_u16()));
    }
    let odd = || tr!("Resposta inesperada do site oficial do 6M.");
    if response.content_length().is_some_and(|n| n > 64 << 10) {
        return Err(odd());
    }
    // Lido em pedaços: sem Content-Length, o limite vale antes de guardar tudo na memória.
    let (mut response, mut body) = (response, Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| offline())? {
        if body.len() + chunk.len() > 64 << 10 {
            return Err(odd());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Inverse of `tag`: the build number recorded as installed.
pub fn build_of(tag: &str) -> Option<u64> {
    tag.strip_prefix("build ")?.parse().ok()
}

/// Refuses a build older than the one installed (the site going back would be a downgrade nobody chose).
pub fn not_older(installed: Option<&str>, offered: u64) -> Result<(), String> {
    match installed.and_then(build_of) {
        Some(have) if offered < have => Err(tr!("O site oficial do 6M oferece o build {offered}, mais antigo que o instalado ({have}). Instalação recusada.", offered = offered, have = have)),
        _ => Ok(()),
    }
}

/// What to install now. Read fresh every time, and refused without a published SHA-256 for the ZIP.
pub async fn pick(http: &reqwest::Client, site: &str) -> Result<Picked, String> {
    let build = build(&small(http, &update_url(site)).await?).ok_or_else(|| tr!("O site oficial do 6M não informou a versão."))?;
    let sums = small(http, &format!("{site}/downloads/SHA256SUMS.txt")).await?;
    let sha256 = crate::github::sha_from_sums(&String::from_utf8_lossy(&sums), ASSET)
        .ok_or_else(|| tr!("O site oficial do 6M não publicou o SHA-256 do pacote. Instalação recusada."))?;
    Ok(Picked {
        tag: tag(build),
        title: tag(build),
        notes: None,
        published: None,
        test: false,
        stale: false,
        variant: "any".into(),
        asset: PickedAsset { name: ASSET.into(), url: format!("{site}/downloads/{ASSET}"), size: None, sha256: Some(sha256) },
        skipped: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_build_is_refused() {
        assert_eq!(build_of("build 214"), Some(214));
        assert_eq!(build_of("p11.200"), None);
        assert!(not_older(Some("build 214"), 213).is_err());
        assert!(not_older(Some("build 214"), 214).is_ok());
        assert!(not_older(Some("p11.200"), 1).is_ok());
        assert!(not_older(None, 1).is_ok());
    }
    use sha2::{Digest, Sha256};
    use std::io::Write;

    #[test]
    fn update_json_fixture() {
        assert_eq!(build(include_bytes!("../tests/fixtures/fastermp-update.json")), Some(214));
        assert_eq!(build(br#"{"build":1,"sha256":"x"}"#), None);
        assert_eq!(build(b"<html>"), None);
        assert_eq!(update_url(SITE), "https://fastermp.app/downloads/update.json");
    }

    fn launcher_zip() -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut bytes));
        for name in [EXE, "launcher.bat", "README.txt"] {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"MZ").unwrap();
        }
        z.finish().unwrap();
        bytes
    }

    async fn site(sums: String, zip: &[u8]) -> mockito::ServerGuard {
        let mut server = mockito::Server::new_async().await;
        server.mock("GET", "/downloads/update.json").with_body(include_str!("../tests/fixtures/fastermp-update.json")).create_async().await;
        server.mock("GET", "/downloads/SHA256SUMS.txt").with_body(sums).create_async().await;
        server.mock("GET", format!("/downloads/{ASSET}").as_str()).with_body(zip).create_async().await;
        server
    }

    async fn fetch(server: &mockito::ServerGuard, dir: &std::path::Path) -> (Picked, std::path::PathBuf) {
        let p = pick(&client(), &server.url()).await.unwrap();
        let file = dir.join("dl.zip");
        crate::install::download(&download_client(), &p.asset.url, &file, p.asset.size, |_, _| {}).await.unwrap();
        (p, file)
    }

    #[tokio::test]
    async fn downloads_checks_and_extracts_launcher() {
        let zip = launcher_zip();
        let server = site(format!("{}  update.json\n{}  {ASSET}\n", "0".repeat(64), hex::encode(Sha256::digest(&zip))), &zip).await;
        let dir = tempfile::tempdir().unwrap();
        let (p, file) = fetch(&server, dir.path()).await;
        assert_eq!(p.tag, "build 214");
        crate::install::verify(&file, p.asset.size, p.asset.sha256.as_deref()).unwrap();
        let game = dir.path().join("game");
        assert_eq!(crate::install::extract(&file, &game.join(SUBDIR), &port().exe, &[]).unwrap(), EXE);
        assert!(game.join(SUBDIR).join("launcher.bat").is_file());
    }

    #[tokio::test]
    async fn refuses_wrong_or_missing_sha() {
        let zip = launcher_zip();
        let server = site(format!("{}  {ASSET}\n", "0".repeat(64)), &zip).await;
        let dir = tempfile::tempdir().unwrap();
        let (p, file) = fetch(&server, dir.path()).await;
        assert!(crate::install::verify(&file, p.asset.size, p.asset.sha256.as_deref()).unwrap_err().contains("não confere"));
        assert!(!file.exists(), "a refused package is deleted");

        let server = site(format!("{}  sixm.dll\n", "0".repeat(64)), &zip).await;
        assert!(pick(&client(), &server.url()).await.unwrap_err().contains("não publicou o SHA-256"));
    }

    #[tokio::test]
    #[ignore = "live: reads the two small files of the official site, never the ZIP"]
    async fn live_official_site() {
        let p = pick(&client(), SITE).await.unwrap();
        println!("{} {:?}", p.tag, p.asset.sha256);
    }

    #[tokio::test]
    async fn follows_no_redirect() {
        let mut server = mockito::Server::new_async().await;
        server.mock("GET", "/downloads/update.json").with_status(302).with_header("location", "https://example.com/x").create_async().await;
        assert!(pick(&client(), &server.url()).await.unwrap_err().contains("HTTP 302"));
    }
}
