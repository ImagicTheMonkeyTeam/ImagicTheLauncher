use std::path::{Path, PathBuf};
use std::sync::OnceLock;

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
pub const CHANGELOG_EN: &str = include_str!("../../NOVIDADES.en.md");
pub const CHANGELOG_ES: &str = include_str!("../../NOVIDADES.es.md");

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

/// A file with this name beside the exe turns the portable mode on.
pub const PORTABLE_MARK: &str = "portatil.txt";

/// Where everything the launcher keeps goes. Nothing is ever copied or removed between the two modes.
#[derive(Debug)]
pub struct Storage {
    pub portable: bool,
    pub data: PathBuf,
    pub downloads: PathBuf,
    /// The folder that refused the portable mode that was asked for.
    pub blocked: Option<PathBuf>,
}

impl Storage {
    /// Why the portable mode is off, in the language of now.
    pub fn warning(&self) -> Option<String> {
        self.blocked.as_ref().map(|dir| tr!("Sem permissão para gravar em {path}. O launcher abriu no modo normal e nada foi apagado. Mova a pasta dele para um local onde você possa gravar.", path = dir.display()))
    }

    /// WebView2's own folder; `None` leaves it where Windows puts it.
    pub fn webview(&self) -> Option<PathBuf> {
        self.portable.then(|| self.data.join("webview"))
    }
}

fn locate(exe_dir: Option<&Path>, appdata: PathBuf, temp: PathBuf) -> Storage {
    let normal = |blocked| Storage { portable: false, data: appdata.join(APP_NAME), downloads: temp.join(APP_NAME).join("downloads"), blocked };
    let Some(dir) = exe_dir.filter(|d| d.join(PORTABLE_MARK).is_file()) else { return normal(None) };
    let data = dir.join("dados");
    let probe = data.join(".gravar");
    match std::fs::create_dir_all(&data).and_then(|_| std::fs::write(&probe, b"")) {
        Ok(()) => {
            let _ = std::fs::remove_file(probe);
            Storage { portable: true, downloads: data.join("downloads"), data, blocked: None }
        }
        Err(_) => normal(Some(dir.to_path_buf())),
    }
}

/// Decided once per run: every path of the launcher comes from here.
pub fn storage() -> &'static Storage {
    static STORAGE: OnceLock<Storage> = OnceLock::new();
    STORAGE.get_or_init(|| {
        let exe = std::env::current_exe().ok();
        let appdata = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        locate(exe.as_deref().and_then(Path::parent), appdata, std::env::temp_dir())
    })
}

pub fn data_dir() -> PathBuf {
    storage().data.clone()
}

pub fn releases_url() -> String {
    format!("{GITHUB_WEB}/{PUBLIC_REPO}/releases/latest")
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marker_beside_the_exe_keeps_everything_in_its_own_folder() {
        let root = tempfile::tempdir().unwrap();
        let (app, temp, exe) = (root.path().join("appdata"), root.path().join("temp"), root.path().join("app"));
        std::fs::create_dir_all(&exe).unwrap();
        let at = || locate(Some(&exe), app.clone(), temp.clone());
        let normal = at();
        assert!(!normal.portable && normal.blocked.is_none() && normal.webview().is_none());
        assert_eq!((normal.data, normal.downloads), (app.join(APP_NAME), temp.join(APP_NAME).join("downloads")));
        assert!(!exe.join("dados").exists(), "normal mode writes nothing beside the exe");

        std::fs::write(exe.join(PORTABLE_MARK), b"").unwrap();
        let portable = at();
        assert!(portable.portable && portable.blocked.is_none());
        assert_eq!(portable.data, exe.join("dados"));
        assert_eq!(portable.downloads, exe.join("dados").join("downloads"));
        assert_eq!(portable.webview(), Some(exe.join("dados").join("webview")));
        assert!(!app.exists() && !temp.exists(), "nothing outside its folder");
        assert!(!exe.join("dados").join(".gravar").exists());
    }

    #[test]
    fn a_folder_that_cannot_be_written_falls_back_and_keeps_what_is_there() {
        let root = tempfile::tempdir().unwrap();
        let exe = root.path().join("app");
        std::fs::create_dir_all(&exe).unwrap();
        std::fs::write(exe.join(PORTABLE_MARK), b"").unwrap();
        // A file where the folder has to be: it cannot be created, as with a protected folder.
        std::fs::write(exe.join("dados"), b"mine").unwrap();
        let got = locate(Some(&exe), root.path().join("appdata"), root.path().join("temp"));
        assert!(!got.portable && got.data == root.path().join("appdata").join(APP_NAME));
        assert!(got.warning().unwrap().contains("modo normal"));
        assert_eq!(std::fs::read(exe.join("dados")).unwrap(), b"mine");
    }
}
