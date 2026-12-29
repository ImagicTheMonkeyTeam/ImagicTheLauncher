pub const APP_NAME: &str = "ImagicTheLauncher";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// Public repo: source code, installers (releases) and data/*.json.
pub const PUBLIC_REPO: &str = "ImagicTheMonkeyTeam/ImagicTheLauncher";

// Public application ID of the Rich Presence app in the Discord Developer Portal (not a secret); empty keeps Rich Presence off.
pub const DISCORD_CLIENT_ID: &str = "1374503052933075015";

pub const PORTWATCH_SITE: &str = "https://portwatch-vi.xyz/";
pub const PORTWATCH_URL: &str = "https://portwatch-vi.xyz/data/community.json";
pub const TRACKER_URL: &str = "https://portwatch-vi.xyz/data/tracker.json";
// Every multiplayer platform in one list (PortWatch, authorised by its owner); SERVERS_URL is the fallback, FasterMP only.
pub const SERVERS_LIVE_URL: &str = "https://portwatch-vi.xyz/api/servers/live";
pub const SERVERS_URL: &str = "https://sixm-servers.vercel.app/api/servers";
pub const LAB_API: &str = "https://portwatch-vi.xyz/api/lab/";
pub const MODS_URL: &str = "https://portwatch-vi.xyz/data/mods.json";
pub const GITHUB_API: &str = "https://api.github.com";
pub const GITHUB_WEB: &str = "https://github.com";

// Public half of the key that signs data/manifest.json and data/news.json (minisign). The private
// half never goes to a repo: %USERPROFILE%\.tauri\imagicthelauncher-data.key.
pub const DATA_PUBLIC_KEY: &str = "RWQxsvTH1KDouWQIJikDdBXGBGCIZ3k9mhd3/eC5RiMyfPEbCYRy+Vlo";

pub const EMBEDDED_MANIFEST: &str = include_str!("../../data/manifest.json");
pub const EMBEDDED_NEWS: &str = include_str!("../../data/news.json");
pub const CHANGELOG: &str = include_str!("../../NOVIDADES.md");

pub fn public_repo_ready() -> bool {
    !PUBLIC_REPO.is_empty() && PUBLIC_REPO != "OWNER/REPO"
}

pub fn data_url(file: &str) -> Option<String> {
    public_repo_ready().then(|| format!("https://raw.githubusercontent.com/{PUBLIC_REPO}/main/data/{file}"))
}

pub fn updater_url() -> Option<String> {
    public_repo_ready().then(|| format!("{GITHUB_WEB}/{PUBLIC_REPO}/releases/latest/download/latest.json"))
}

pub fn user_agent() -> String {
    format!("{APP_NAME}/{VERSION}")
}

pub fn data_dir() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA").map(Into::into).unwrap_or_else(std::env::temp_dir);
    std::path::PathBuf::from(base).join(APP_NAME)
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
