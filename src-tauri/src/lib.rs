#[macro_use]
mod i18n;
mod adopt;
mod cache;
mod config;
mod crash;
mod discord;
mod forge;
mod game;
mod github;
mod install;
mod keys;
mod lab;
mod launch;
mod localmod;
mod manifest;
mod mods;
mod news;
mod portwatch;
mod profiles;
mod recommend;
mod resolve;
mod runtimes;
mod savehead;
mod saves;
mod servers;
mod sessions;
mod settings;
mod shaders;
mod shortcut;
mod since;
mod sixm;
mod sixm_port;
mod space;
mod support;
mod system;
mod tracker;
mod transfer;

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

use manifest::Manifest;
use portwatch::Vendor;
use resolve::Resolution;
use settings::{Install, ModInstall, Settings};

struct App {
    settings: Mutex<Settings>,
    settings_path: PathBuf,
    cache_dir: PathBuf,
    http: reqwest::Client,
    gh: github::GitHub,
    manifest: Mutex<(Manifest, &'static str)>,
    child: Mutex<Option<Running>>,
    last_exit: Mutex<Option<(String, Option<i32>)>>,
    last_session: Mutex<Option<sessions::Session>>,
    busy: Mutex<Option<String>>,
    /// "Cancelar" do download de um port.
    cancel: tokio::sync::Notify,
    /// The 6M opened by this launcher, with whatever it opened.
    sixm: Mutex<Option<launch::Job>>,
    system: system::System,
    /// The shader preparation under way.
    shaders: shaders::Active,
    discord: std::sync::Arc<Mutex<Option<std::fs::File>>>,
    /// Port id asked by a shortcut (`--play`), until the screen takes it.
    play: Mutex<Option<String>>,
    /// Mod file chosen in the dialog, with its SHA-256: the screen never sends a path.
    picked_mod: Mutex<Option<(PathBuf, String)>>,
}

type Res<T> = Result<T, String>;

/// The port session the launcher opened. It lasts while any process in the job lives, so a port
/// that opens the game and exits (its own launcher) still counts as playing.
struct Running {
    id: String,
    child: std::process::Child,
    job: Option<launch::Job>,
    code: Option<i32>,
    stopped: bool,
    tag: String,
    started: u64,
    /// Mods folder moved aside for "play without mods"; put back when the session ends.
    parked: Option<PathBuf>,
    setup: since::Setup,
    /// Largest working set seen for the whole process tree, in bytes.
    ram_peak: u64,
}

fn sessions_path() -> PathBuf {
    config::data_dir().join("sessoes.json")
}

fn portwatch_error(e: cache::FetchError) -> String {
    match e {
        cache::FetchError::Offline => tr!("Sem conexão com o PortWatch e nenhum dado guardado."),
        cache::FetchError::Invalid => tr!("O PortWatch respondeu num formato que não conhecemos."),
    }
}

impl App {
    fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    // Grava no disco (o antivírus pode segurar o arquivo): todo comando que chama isto é `async`, fora da thread da janela.
    fn update(&self, change: impl FnOnce(&mut Settings)) -> Res<()> {
        let mut s = self.settings.lock().unwrap();
        change(&mut s);
        s.save(&self.settings_path)
    }

    fn vendor(&self) -> Vendor {
        self.settings().vendor.or(self.system.vendor).unwrap_or(Vendor::Unknown)
    }

    fn manifest(&self) -> Manifest {
        self.manifest.lock().unwrap().0.clone()
    }

    fn port(&self, id: &str) -> Res<manifest::Port> {
        let manifest = self.manifest();
        if let Some(b) = manifest.blocked(id) {
            return Err(tr!("Este port foi retirado do launcher. {reason}", reason = b.reason));
        }
        if id == sixm::ID {
            return Ok(sixm::port());
        }
        manifest.port(id).cloned().ok_or_else(|| tr!("Port não encontrado na nossa lista."))
    }

    fn game_dir(&self) -> Res<PathBuf> {
        self.settings().game_dir.map(PathBuf::from).ok_or_else(|| tr!("Escolha a pasta do jogo primeiro."))
    }

    fn presence(&self, game: Option<String>) {
        if !self.settings().discord.unwrap_or(true) || config::DISCORD_CLIENT_ID.is_empty() {
            return;
        }
        let slot = self.discord.clone();
        std::thread::spawn(move || discord::show(&slot, discord::open, config::DISCORD_CLIENT_ID, game.as_deref(), config::now()));
    }

    fn refresh_presence(&self) {
        self.presence(self.playing().and_then(|id| self.port(&id).ok()).map(|p| p.name));
    }

    fn playing(&self) -> Option<String> {
        let mut slot = self.child.lock().unwrap();
        let r = slot.as_mut()?;
        match r.child.try_wait() {
            Ok(None) => {
                r.ram_peak = r.ram_peak.max(r.job.as_ref().map_or(0, |j| j.working_set()));
                return Some(r.id.clone());
            }
            Ok(Some(status)) => {
                r.code.get_or_insert(status.code().unwrap_or(0));
            }
            Err(_) => {}
        }
        if let Some(job) = &r.job {
            r.ram_peak = r.ram_peak.max(job.working_set());
            if job.active() > 0 {
                return Some(r.id.clone());
            }
        }
        let ended = slot.take()?;
        if let Some(dir) = &ended.parked {
            let _ = mods::unpark(dir);
        }
        let (fps, vram_mb) = sessions::from_log(&read_from(&log_path(&ended.id), u64::MAX, 8 << 20).0);
        let session = sessions::Session {
            port: ended.id.clone(),
            tag: ended.tag.clone(),
            start: ended.started,
            seconds: config::now().saturating_sub(ended.started),
            code: ended.code,
            stopped: ended.stopped,
            crashed: sessions::crashed(ended.code, ended.stopped),
            fps,
            vram_mb,
            ram_mb: (ended.ram_peak > 0).then_some(ended.ram_peak >> 20),
            no_mods: ended.parked.is_some(),
            setup: Some(ended.setup.clone()),
        };
        let _ = sessions::add(&sessions_path(), session.clone());
        *self.last_session.lock().unwrap() = Some(session);
        if !ended.stopped {
            *self.last_exit.lock().unwrap() = Some((ended.id, ended.code));
        }
        self.presence(None);
        None
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Boot {
    version: String,
    settings: Settings,
    system: system::System,
    vendor: Vendor,
    public_repo: bool,
    whats_new: Vec<news::Section>,
    playing: Option<String>,
    discord_ready: bool,
    game: Option<game::Copy>,
    language: &'static str,
}

fn use_language(s: &Settings) {
    i18n::set(s.language.as_deref().map(i18n::Lang::of).unwrap_or_else(i18n::system));
}

/// `None` follows Windows. Returns the language in use.
#[tauri::command(async)]
fn set_language(app: State<App>, language: Option<String>) -> Res<&'static str> {
    app.update(|s| s.language = language.map(|l| i18n::Lang::of(&l).code().to_string()))?;
    use_language(&app.settings());
    app.refresh_presence();
    Ok(i18n::now().code())
}

// Async: it touches the game folder, which can be a slow or disconnected drive.
#[tauri::command(async)]
fn boot(app: State<App>) -> Boot {
    let s = app.settings();
    if let Some(dir) = s.game_dir.as_deref() {
        if !game::is_game_dir(Path::new(dir)) {
            let fixed = game::choose(Path::new(dir)).dir;
            let _ = app.update(|s| s.game_dir = fixed.or(s.game_dir.take()));
        }
    }
    // A launcher closed during a "play without mods" session left the mods aside: put them back.
    // One closed in the middle of an install left `<port>.new` (marked as ours): it goes.
    if let (None, Some(dir)) = (app.playing(), app.settings().game_dir) {
        for subdir in app.manifest().ports.iter().map(|p| p.subdir.clone()).chain([sixm::SUBDIR.to_string()]) {
            let dest = Path::new(&dir).join(subdir);
            install::clean_staged(&dest);
            install::recover(&dest);
        }
        for p in app.manifest().ports.iter().filter(|p| p.mods_dir.is_some()) {
            let _ = mods::unpark(&Path::new(&dir).join(&p.subdir).join(p.mods_dir.as_deref().unwrap_or_default().replace('/', "\\")));
        }
    }
    let seen = s.last_seen_version.clone();
    let whats_new = news::changelog_in(i18n::now())
        .into_iter()
        .filter(|sec| seen.as_deref().is_some_and(|v| news::newer(&sec.version, v)) && !news::newer(&sec.version, config::VERSION))
        .collect();
    app.refresh_presence();
    Boot {
        version: config::VERSION.into(),
        settings: app.settings(),
        system: app.system.clone(),
        vendor: app.vendor(),
        public_repo: config::public_repo_ready(),
        whats_new,
        playing: app.playing(),
        discord_ready: !config::DISCORD_CLIENT_ID.is_empty(),
        language: i18n::now().code(),
        game: app.settings().game_dir.and_then(|d| game::copy_info(Path::new(&d))),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    #[serde(flatten)]
    build: portwatch::Build,
    fps_mine: Option<f64>,
    fits: bool,
    /// Why it is out of "Para o meu PC", or why it only just fits.
    fit_note: Option<String>,
    installable: bool,
    /// Offline at the source: it cannot be downloaded any more.
    down: bool,
    installed: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CatalogView {
    updated: String,
    testers: u64,
    reports: u64,
    saved: u64,
    stale: bool,
    rows: Vec<Row>,
}

#[tauri::command]
async fn catalog(app: State<'_, App>, force: bool) -> Res<CatalogView> {
    let (catalog, fetched) = app.community(force).await?;
    let manifest = app.manifest();
    let s = app.settings();
    let vendor = app.vendor();
    let rows = catalog
        .builds
        .into_iter()
        .filter(|b| manifest.blocked(&b.id).is_none())
        .map(|b| {
            let (fits, fit_note) = b.fit_note(vendor, app.system.vram_gb, app.system.ram_gb);
            let down = manifest.port(&b.id).is_some_and(|p| p.down);
            match down && s.install(&b.id).is_none() {
                true => (b, down, false, Some(tr!("Saiu do ar na página do autor: não dá mais para baixar."))),
                false => (b, down, fits, fit_note),
            }
        })
        .map(|(b, down, fits, fit_note)| Row {
            down,
            fps_mine: b.fps_for(vendor),
            fits,
            fit_note,
            installable: manifest.port(&b.id).is_some(),
            installed: s.install(&b.id).map(|i| i.tag.clone()),
            build: b,
        })
        .collect();
    Ok(CatalogView {
        updated: catalog.updated,
        testers: catalog.testers,
        reports: catalog.reports,
        saved: fetched.saved,
        stale: fetched.stale,
        rows,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ManifestView {
    source: &'static str,
    ports: Vec<manifest::Port>,
    removed_notice: Option<String>,
    lab: bool,
}

impl App {
    async fn load_manifest(&self, force: bool) {
        let Some(url) = config::data_url("manifest.json") else { return };
        let signed = cache::fetch_signed(&self.http, &self.cache_dir, &url, 30 * 60, force, Manifest::embedded().revision, |b| Manifest::parse(b).is_some()).await;
        if signed.refused {
            log_line("launcher.log", "manifest.json publicado sem assinatura válida: ficou a cópia guardada ou a embutida");
        }
        if let Some((m, stale)) = signed.got.and_then(|g| Some((Manifest::parse(&g.body)?, g.stale))) {
            let (m, used) = m.over(Manifest::embedded());
            *self.manifest.lock().unwrap() = (m, if !used { "embutido" } else if stale { "cache" } else { "remoto" });
        }
    }
}

#[tauri::command]
async fn manifest_load(app: State<'_, App>, force: bool) -> Res<ManifestView> {
    app.load_manifest(force).await;
    let (manifest, source) = app.manifest.lock().unwrap().clone();
    let s = app.settings();
    let removed_notice = s
        .selected
        .as_deref()
        .and_then(|id| manifest.blocked(id).map(|b| (id, b)))
        .map(|(id, b)| tr!("O port {id} foi retirado do launcher. {reason} Os arquivos instalados continuam na sua pasta.", id = id, reason = b.reason));
    Ok(ManifestView { source, lab: manifest.lab, ports: manifest.ports, removed_notice })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PortView {
    port: manifest::Port,
    resolution: Resolution,
    install: Option<Install>,
    installed_present: bool,
    pinned: Option<String>,
    runtimes: Vec<runtimes::Status>,
    has_vendor_variants: bool,
    /// Tag of the version kept on disk by the last update; "voltar" needs no download.
    rollback: Option<String>,
}

#[tauri::command]
async fn port_view(app: State<'_, App>, id: String) -> Res<PortView> {
    let port = app.port(&id)?;
    let s = app.settings();
    let pinned = s.pinned.get(&id).cloned();
    let resolution = resolve::resolve(&app.gh, &port, app.vendor(), pinned.as_deref()).await;
    let install = s.install(&id).cloned();
    let game = s.game_dir.as_deref().map(PathBuf::from);
    let installed_present = match (&install, &game) {
        (Some(i), Some(g)) => g.join(&i.exe).is_file(),
        _ => false,
    };
    let rollback = match (&install, &game) {
        (Some(i), Some(g)) if installed_present => local_previous(g, &port, i),
        _ => None,
    };
    let game = game.filter(|_| installed_present);
    Ok(PortView {
        rollback,
        runtimes: runtimes::status(&port, &app.manifest().runtimes, app.vendor(), game.as_deref()),
        has_vendor_variants: port.has_vendor_variants(),
        port,
        resolution,
        install,
        installed_present,
        pinned,
    })
}

#[tauri::command]
async fn port_versions(app: State<'_, App>, id: String) -> Res<Vec<resolve::VersionItem>> {
    let port = app.port(&id)?;
    resolve::versions(&app.gh, &port, app.vendor()).await.map_err(|r| match r {
        Resolution::Unavailable { reason, .. } => reason,
        Resolution::Offline { .. } => tr!("Sem conexão com o GitHub."),
        _ => tr!("Ainda não tem versão publicada."),
    })
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Progress {
    id: String,
    phase: &'static str,
    done: u64,
    total: Option<u64>,
}

struct BusyGuard<'a>(&'a Mutex<Option<String>>);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        *self.0.lock().unwrap() = None;
    }
}

impl App {
    /// One action at a time (play, install, go back, mods, runtimes, restore, launcher update), and
    /// none while a port runs. The slot is taken before any await, so two actions cannot both pass.
    fn claim(&self, doing: String, closed_first: &str) -> Res<BusyGuard<'_>> {
        let mut busy = self.busy.lock().unwrap();
        if let Some(now) = busy.as_deref() {
            return Err(tr!("Espere terminar: {now}.", now = now));
        }
        if let Some(running) = self.playing() {
            return Err(if closed_first.is_empty() { tr!("O {name} já está aberto.", name = self.port(&running).map(|p| p.name).unwrap_or(running)) } else { closed_first.into() });
        }
        *busy = Some(doing);
        Ok(BusyGuard(&self.busy))
    }
}

#[tauri::command]
async fn port_install(handle: AppHandle, app: State<'_, App>, id: String, tag: Option<String>, repair: Option<bool>) -> Res<Install> {
    let port = app.port(&id)?;
    let game_dir = app.game_dir()?;
    // A repair downloads the installed version again and leaves the pin as it is. An adopted port
    // has no known version to repair: it gets the official one.
    let repair = repair == Some(true) && app.settings().install(&id).is_none_or(|i| i.tag != adopt::UNKNOWN);
    let tag = match repair {
        true => Some(app.settings().install(&id).ok_or_else(|| tr!("Instale o port primeiro."))?.tag.clone()),
        false => tag,
    };
    let _guard = app.claim(tr!("a instalação do {name}", name = port.name), &tr!("Feche o jogo antes de instalar ou atualizar."))?;
    // Armado já aqui: o "Cancelar" aparece desde o clique, e um aviso dado enquanto a versão ainda é lida se perderia.
    let cancelled = app.cancel.notified();
    tokio::pin!(cancelled);
    cancelled.as_mut().enable();
    // 6M is not on GitHub: its official site only serves the latest build.
    let official = id == sixm::ID;
    let resolution = match official {
        true => {
            let picked = sixm::pick(&sixm::client(), sixm::SITE).await?;
            let installed = app.settings().install(sixm::ID).map(|i| i.tag.clone());
            sixm::not_older(installed.as_deref(), sixm::build_of(&picked.tag).unwrap_or(0))?;
            Resolution::Ready(Box::new(picked))
        }
        false => resolve::resolve(&app.gh, &port, app.vendor(), tag.as_deref()).await,
    };
    let picked = match resolution {
        Resolution::Ready(p) => p,
        Resolution::Unavailable { reason, .. } => return Err(reason),
        Resolution::NoAsset { message } => return Err(message),
        Resolution::NoRelease => return Err(tr!("Este port ainda não tem versão publicada.")),
        Resolution::Offline { .. } => return Err(tr!("Não foi possível conectar ao GitHub. Verifique sua internet.")),
    };
    install::writable(&game_dir)?;
    let emit = |phase, done, total| {
        let _ = handle.emit("install-progress", Progress { id: id.clone(), phase, done, total });
    };
    let downloads = install::downloads_dir();
    let file = downloads.join(install::download_name(&id, &picked.tag, &picked.asset.name));
    if let Some(size) = picked.asset.size.filter(|_| !file.is_file()) {
        let have = std::fs::metadata(format!("{}.part", file.display())).map_or(0, |m| m.len());
        let zip = picked.asset.name.to_ascii_lowercase().ends_with(".zip");
        let dest = game_dir.join(&port.subdir);
        let carried = if zip { tokio::task::spawn_blocking(move || install::carried_size(&dest)).await.map_err(|e| e.to_string())? } else { 0 };
        space::enough(&space::download_needs(&downloads, &game_dir, size, have, zip, carried), space::free)?;
    }
    let fetched = async {
        let client = if official { sixm::download_client() } else { install::download_client() };
        install::download(&client, &picked.asset.url, &file, picked.asset.size, |d, t| emit("baixando", d, t)).await?;
        emit("conferindo", 0, None);
        let (size, sha, check_file) = (picked.asset.size, picked.asset.sha256.clone(), file.clone());
        tokio::task::spawn_blocking(move || install::verify(&check_file, size, sha.as_deref())).await.map_err(|e| e.to_string())?
    };
    let fetched = tokio::select! {
        done = fetched => done,
        _ = cancelled => Err(tr!("Download cancelado. Na próxima vez ele continua de onde parou.")),
    };
    if let Err(e) = fetched {
        // The author changed or removed the file on the same tag: read the release list again next time.
        if !official && install::source_changed(&e) {
            resolve::forget(&app.gh, &port, tag.as_deref());
        }
        return Err(e);
    }
    emit("instalando", 0, None);
    let installed = port_place(&app, &port, &id, &game_dir, &picked, &file, repair).await;
    if installed.as_ref().is_err_and(|e| install::bad_download(e)) {
        // A bad package (or a full disk) goes; held files (port open, antivirus) keep it for the retry.
        let _ = std::fs::remove_file(&file);
    }
    let record = installed?;
    let notes = picked.notes.clone().filter(|_| !official);
    app.update(|s| {
        s.note_update(&id, &record, notes);
        s.record(&id, record.clone());
        match (&tag, repair) {
            (_, true) => None,
            (Some(t), _) => s.pinned.insert(id.clone(), t.clone()),
            (None, _) => s.pinned.remove(&id),
        };
    })?;
    emit("pronto", 0, None);
    Ok(record)
}

async fn port_place(app: &App, port: &manifest::Port, id: &str, game_dir: &Path, picked: &resolve::Picked, file: &Path, repair: bool) -> Res<Install> {
    let (id, game_dir, port, file) = (id.to_string(), game_dir.to_path_buf(), port.clone(), file.to_path_buf());
    let dest = game_dir.join(&port.subdir);
    let current = app.settings().install(&id).cloned().filter(|i| repair || game_dir.join(&i.exe).is_file());
    // Reinstalling the installed version is a repair: the version kept for "voltar" stays as it is.
    let keep_old = !repair && current.as_ref().is_none_or(|c| c.tag != picked.tag);
    if current.is_some() {
        let (app_dir, port2) = (game_dir.clone(), port.clone());
        let keep = app.backup_keep();
        tokio::task::spawn_blocking(move || match saves_dir(&app_dir, &port2) {
            Some(dir) => saves::backup(&dir, &backups_dir(&port2.id), "atualizar", false, config::now(), keep).map(drop),
            None => Ok(()),
        })
        .await
        .map_err(|e| e.to_string())??;
    }
    let (asset_name, exe_names, clean_dirs, keep_dirs) = (picked.asset.name.clone(), port.exe.clone(), port.clean_dirs.clone(), keep_dirs(&port));
    let src = file.clone();
    let exe_rel = tokio::task::spawn_blocking(move || {
        if !asset_name.to_ascii_lowercase().ends_with(".zip") {
            install::place_exe(&src, &dest, exe_names.first().map(String::as_str).unwrap_or(&asset_name), keep_old)
        } else {
            install::install_zip(&src, &dest, &exe_names, &clean_dirs, &keep_dirs, keep_old)
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    let exe = Path::new(&port.subdir).join(exe_rel.replace('/', "\\")).to_string_lossy().into_owned();
    let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
    let _ = std::fs::remove_file(&file);
    let previous = current.as_ref().map(|i| i.tag.clone()).filter(|t| *t != picked.tag && t != adopt::UNKNOWN);
    let before = match (&current, keep_old) {
        (Some(c), false) => c.before.clone(),
        (Some(c), true) => Some(Box::new(Install { before: None, ..c.clone() })),
        _ => None,
    };
    Ok(Install {
        tag: picked.tag.clone(),
        exe_sha256: install::sha256_file(&game_dir.join(&exe)).ok(),
        exe,
        asset: picked.asset.name.clone(),
        size,
        sha256: picked.asset.sha256.clone(),
        variant: picked.variant.clone(),
        previous: previous.or_else(|| current.as_ref().and_then(|i| i.previous.clone())),
        installed_at: config::now(),
        before,
    })
}

fn keep_dirs(port: &manifest::Port) -> Vec<String> {
    let in_port = port.saves.iter().filter_map(|t| t.strip_prefix("{portDir}")).map(|r| r.trim_start_matches(['\\', '/']).to_string());
    port.mods_dir.iter().cloned().chain(in_port).filter(|d| !d.is_empty()).collect()
}

fn saves_dir(game_dir: &Path, port: &manifest::Port) -> Option<PathBuf> {
    saves::resolve(&port.saves, &game_dir.join(&port.subdir), |v| std::env::var(v).ok())
}

/// Folders no save operation may replace (or hold).
fn protected_dirs(game_dir: &Path, port: &manifest::Port) -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from).unwrap_or_default();
    vec![game_dir.join(&port.subdir), game_dir.to_path_buf(), env("USERPROFILE"), env("APPDATA"), env("LOCALAPPDATA"), env("SystemRoot"), config::data_dir()]
}

fn backups_dir(id: &str) -> PathBuf {
    config::data_dir().join("backups").join(id)
}

impl App {
    fn backup_keep(&self) -> usize {
        self.settings().backup_keep.unwrap_or(10) as usize
    }

    /// Automatic backup before playing or updating; ports whose save folder we do not know are skipped.
    fn auto_backup(&self, game_dir: &Path, port: &manifest::Port, reason: &str) -> Res<()> {
        match saves_dir(game_dir, port) {
            Some(dir) => saves::backup(&dir, &backups_dir(&port.id), reason, false, config::now(), self.backup_keep()).map(drop),
            None => Ok(()),
        }
    }
}

/// The exe file name when the port is a single exe (kept as `.bak`), `None` for a zip (kept as `<port>.old`).
fn exe_only(install: &Install) -> Option<String> {
    (!install.asset.to_ascii_lowercase().ends_with(".zip")).then(|| Path::new(&install.exe).file_name().map(|n| n.to_string_lossy().into_owned())).flatten()
}

fn local_previous(game_dir: &Path, port: &manifest::Port, install: &Install) -> Option<String> {
    let before = install.before.as_ref()?;
    install::has_previous(&game_dir.join(&port.subdir), exe_only(install).as_deref()).then(|| before.tag.clone())
}

/// Stops the port download in progress; the `.part` stays, so the next try goes on from where it was.
#[tauri::command]
fn install_cancel(app: State<App>) {
    app.cancel.notify_waiters();
}

/// Goes back to the version the last update kept on disk, without downloading, and pins it.
#[tauri::command]
async fn port_rollback(app: State<'_, App>, id: String) -> Res<Install> {
    let port = app.port(&id)?;
    let game_dir = app.game_dir()?;
    let _guard = app.claim(tr!("a volta de versão do {name}", name = port.name), &tr!("Feche o jogo antes de voltar de versão."))?;
    let current = app.settings().install(&id).cloned().ok_or_else(|| tr!("Instale o port primeiro."))?;
    let before = local_previous(&game_dir, &port, &current).and(current.before.clone()).ok_or_else(|| tr!("A versão anterior não está mais no PC. Use Versões."))?;
    app.auto_backup(&game_dir, &port, "atualizar")?;
    let dest = game_dir.join(&port.subdir);
    let (clean_dirs, keep, exe) = (port.clean_dirs.clone(), keep_dirs(&port), exe_only(&current));
    let exe_rel = Path::new(&current.exe).strip_prefix(&port.subdir).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
    tokio::task::spawn_blocking(move || match exe {
        Some(name) => install::rollback_exe(&dest, &name),
        None => install::rollback_dir(&dest, &clean_dirs, &keep, &exe_rel),
    })
    .await
    .map_err(|e| e.to_string())??;
    // The version left behind is the one "voltar" goes back to next.
    let record = Install { previous: Some(current.tag.clone()), before: Some(Box::new(Install { before: None, ..current })), ..*before };
    app.update(|s| {
        s.record(&id, record.clone());
        s.update_notes.remove(&id);
        match record.tag == adopt::UNKNOWN {
            true => s.pinned.remove(&id),
            false => s.pinned.insert(id.clone(), record.tag.clone()),
        };
    })?;
    Ok(record)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Uninstall {
    dir: String,
    /// Saves found inside the port folder: backed up before it goes.
    saves_inside: bool,
    /// We know where this port keeps its saves, inside or outside its folder.
    saves_known: bool,
}

/// Deletes an installed port: its folder and the versions kept beside it. Saves inside the folder
/// are backed up first; saves outside it and every backup stay. `dry`: only the checks and the plan.
#[tauri::command]
async fn port_uninstall(app: State<'_, App>, id: String, dry: bool) -> Res<Uninstall> {
    let port = app.port(&id)?;
    let game_dir = app.game_dir()?;
    let _guard = app.claim(tr!("a desinstalação do {name}", name = port.name), &tr!("Feche o jogo antes de desinstalar."))?;
    let install = app.settings().install(&id).cloned().ok_or_else(|| tr!("Este port não está instalado nesta pasta do jogo."))?;
    let ours = [config::data_dir(), app.cache_dir.clone(), install::downloads_dir()];
    let target = install::uninstall_target(&game_dir, &port.subdir, &install.exe, &ours)?;
    let titles = app.manifest().ports.iter().flat_map(|p| p.saves.iter().filter_map(|t| saves::title(t))).collect();
    let mut saves: Vec<PathBuf> = port
        .saves
        .iter()
        .filter_map(|t| saves::resolve(std::slice::from_ref(t), &target, |v| std::env::var(v).ok()))
        .filter(|d| d.is_dir() && std::fs::canonicalize(d).is_ok_and(|c| c.starts_with(&target)))
        .collect();
    // A save folder we were not told about goes with the port folder all the same.
    for dir in saves::inside(&target, &titles) {
        if !saves.iter().any(|s| std::fs::canonicalize(s).is_ok_and(|s| std::fs::canonicalize(&dir).is_ok_and(|d| d.starts_with(s)))) {
            saves.push(dir);
        }
    }
    let plan = Uninstall { dir: game_dir.join(&port.subdir).to_string_lossy().into_owned(), saves_inside: !saves.is_empty(), saves_known: !port.saves.is_empty() };
    if dry {
        return Ok(plan);
    }
    let keep = app.backup_keep();
    tokio::task::spawn_blocking(move || {
        for dir in &saves {
            // Always written: skipped as unchanged, the only copy would be an automatic backup that rotates out.
            saves::backup(dir, &backups_dir(&id), "desinstalar", true, config::now(), keep)?;
        }
        install::remove_port(&target)
    })
    .await
    .map_err(|e| e.to_string())??;
    app.update(|s| s.forget_install(&port.id))?;
    Ok(plan)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct RuntimeProgress {
    id: String,
    name: String,
    done: u64,
    total: Option<u64>,
    line: Option<String>,
    /// This item is in place (its SHA-256 checked): the screen marks it installed right away.
    finished: bool,
}

/// Installs the missing runtimes of a port (or just `name`), following only the manifest's fixed recipe.
/// Every line goes to `logs\runtimes-<port>.log` and to the UI.
#[tauri::command]
async fn runtimes_install(handle: AppHandle, app: State<'_, App>, id: String, name: Option<String>) -> Res<Vec<runtimes::Status>> {
    let port = app.port(&id)?;
    let game_dir = app.game_dir()?;
    let installed = app.settings().install(&id).is_some_and(|i| game_dir.join(&i.exe).is_file());
    if !installed {
        return Err(tr!("Instale o port antes dos runtimes."));
    }
    let _guard = app.claim(tr!("a instalação dos runtimes do {name}", name = port.name), &tr!("Feche o jogo antes de instalar os runtimes."))?;
    let manifest = app.manifest();
    let vendor = app.vendor();
    let missing: Vec<String> = runtimes::status(&port, &manifest.runtimes, vendor, Some(&game_dir))
        .into_iter()
        .filter(|s| s.auto && s.applies && s.present == Some(false) && name.as_ref().is_none_or(|n| *n == s.name))
        .map(|s| s.name)
        .collect();
    let log_path = config::data_dir().join("logs").join(format!("runtimes-{id}.log"));
    let _ = std::fs::create_dir_all(config::data_dir().join("logs"));
    let log = std::sync::Arc::new(Mutex::new(std::fs::File::create(&log_path).ok()));
    let say = |item: &str, line: &str| {
        if let Some(f) = log.lock().unwrap().as_mut() {
            use std::io::Write;
            let _ = writeln!(f, "[{item}] {line}");
        }
        let _ = handle.emit("runtime-progress", RuntimeProgress { id: id.clone(), name: item.into(), done: 0, total: None, line: Some(line.into()), finished: false });
    };
    let fail = |item: &str, e: String| {
        say(item, &e);
        format!("{e} Log: {}", log_path.display())
    };
    let client = install::download_client();
    let dir = runtimes::runtime_dir(&port, &game_dir);
    for (item, def) in runtimes::wanted(&port, &manifest.runtimes, vendor).into_iter().filter(|(n, _)| missing.iter().any(|m| m == n)) {
        let Some(dir) = dir.as_ref() else { break };
        say(item, &tr!("Baixando {name} de {source} (fonte oficial)", name = def.label, source = def.source().unwrap_or("?")));
        let emit = |done, total| {
            let _ = handle.emit("runtime-progress", RuntimeProgress { id: id.clone(), name: item.into(), done, total, line: None, finished: false });
        };
        runtimes::install(&client, &install::downloads_dir(), item, def, dir, emit).await.map_err(|e| fail(item, e))?;
        say(item, &tr!("SHA-256 conferido e gravado em {path}", path = dir.join(&def.folder).display()));
        let _ = handle.emit("runtime-progress", RuntimeProgress { id: id.clone(), name: item.into(), done: 0, total: None, line: None, finished: true });
    }
    for w in port.winget.iter().filter(|w| missing.contains(&w.id)) {
        say(&w.id, &format!("winget {}", runtimes::winget_args(&w.id).join(" ")));
        say(&w.id, &tr!("Aprove o pedido de permissão do Windows (ele pode estar piscando na barra de tarefas)."));
        let (w2, handle2, log2, id2) = (w.clone(), handle.clone(), log.clone(), id.clone());
        tokio::task::spawn_blocking(move || {
            runtimes::install_winget(&w2, |args, on| runtimes::run_hidden("winget", args, Duration::from_secs(10 * 60), on), &mut |line| {
                if let Some(f) = log2.lock().unwrap().as_mut() {
                    use std::io::Write;
                    let _ = writeln!(f, "[{}] {line}", w2.id);
                }
                let _ = handle2.emit("runtime-progress", RuntimeProgress { id: id2.clone(), name: w2.id.clone(), done: 0, total: None, line: Some(line.into()), finished: false });
            })
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| fail(&w.id, e))?;
        say(&w.id, &tr!("Instalado pelo winget (o winget confere o hash do instalador da Microsoft)"));
        let _ = handle.emit("runtime-progress", RuntimeProgress { id: id.clone(), name: w.id.clone(), done: 0, total: None, line: None, finished: true });
    }
    Ok(runtimes::status(&port, &manifest.runtimes, vendor, Some(&game_dir)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModPort {
    id: String,
    name: String,
    /// The catalog mods this port can load (Yotikz: only .dll); the others are not offered for it.
    fits: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModsView {
    updated: String,
    saved: u64,
    stale: bool,
    pick: Option<String>,
    mods: Vec<mods::Mod>,
    installable: Vec<mods::Entry>,
    installs: std::collections::BTreeMap<String, ModInstall>,
    ports: Vec<ModPort>,
}

impl App {
    async fn community(&self, force: bool) -> Res<(portwatch::Catalog, cache::Fetched)> {
        let fetched = cache::fetch(&self.http, &self.cache_dir, config::PORTWATCH_URL, 15 * 60, force, 8 << 20, |b| {
            portwatch::parse(b).is_some()
        })
        .await
        .map_err(portwatch_error)?;
        Ok((portwatch::parse(&fetched.body).ok_or_else(|| tr!("Dados guardados inválidos."))?, fetched))
    }

    async fn tracker(&self) -> Res<(tracker::Tracker, bool)> {
        let fetched = cache::fetch(&self.http, &self.cache_dir, config::TRACKER_URL, 30 * 60, false, 8 << 20, |b| {
            tracker::parse(b).is_some()
        })
        .await
        .map_err(portwatch_error)?;
        Ok((tracker::parse(&fetched.body).ok_or_else(|| tr!("Dados guardados inválidos."))?, fetched.stale))
    }

    fn port_installed(&self, port: &manifest::Port) -> bool {
        let s = self.settings();
        match (s.install(&port.id), s.game_dir.as_deref()) {
            (Some(i), Some(g)) => Path::new(g).join(&i.exe).is_file(),
            _ => false,
        }
    }

    fn mods_target(&self, port_id: &str) -> Res<(manifest::Port, PathBuf, PathBuf)> {
        let port = self.port(port_id)?;
        let game = self.game_dir()?;
        let dir = port.mods_dir.clone().ok_or_else(|| tr!("Este port não tem pasta de mods na nossa lista."))?;
        if !self.port_installed(&port) {
            return Err(tr!("Instale o port antes dos mods."));
        }
        let target = game.join(&port.subdir).join(dir.replace('/', "\\"));
        Ok((port, game, target))
    }

    fn fitting_mods(port: &manifest::Port, mods: &[mods::Entry]) -> Vec<String> {
        mods.iter().filter(|m| App::mod_fits(port, &m.asset).is_ok()).map(|m| m.id.clone()).collect()
    }

    /// The port loads only some kinds of file from its mods folder (Yotikz: only .dll).
    fn mod_fits(port: &manifest::Port, file: &str) -> Res<()> {
        let lower = file.to_ascii_lowercase();
        match port.mods_accept.is_empty() || port.mods_accept.iter().any(|e| lower.ends_with(&e.to_ascii_lowercase())) {
            true => Ok(()),
            false => Err(tr!("O {name} só carrega {types} da pasta de mods; este mod é {found}.", name = port.name, types = port.mods_accept.join(", "), found = lower.rsplit_once('.').map(|(_, e)| format!(".{e}")).unwrap_or_default())),
        }
    }
}

#[tauri::command]
async fn mods_load(app: State<'_, App>, force: bool) -> Res<ModsView> {
    let fetched = cache::fetch(&app.http, &app.cache_dir, config::MODS_URL, 60 * 60, force, 16 << 20, |b| mods::parse(b).is_some())
        .await
        .map_err(portwatch_error)?;
    let catalog = mods::parse(&fetched.body).ok_or_else(|| tr!("Dados guardados inválidos."))?;
    let manifest = app.manifest();
    let ports = manifest
        .ports
        .iter()
        .filter(|p| p.mods_dir.is_some() && manifest.blocked(&p.id).is_none() && app.port_installed(p))
        .map(|p| ModPort { id: p.id.clone(), name: p.name.clone(), fits: App::fitting_mods(p, &manifest.mods) })
        .collect();
    Ok(ModsView {
        updated: catalog.updated,
        saved: fetched.saved,
        stale: fetched.stale,
        pick: catalog.pick,
        mods: catalog.mods,
        installable: manifest.mods,
        installs: app.settings().mods_here(),
        ports,
    })
}

#[tauri::command]
async fn mod_install(app: State<'_, App>, id: String, port: String) -> Res<ModInstall> {
    let entry = app.manifest().mod_entry(&id).cloned().ok_or_else(|| tr!("Este mod não tem instalação pelo launcher. Veja no GitHub."))?;
    let (target_port, game, target_dir) = app.mods_target(&port)?;
    App::mod_fits(&target_port, &entry.asset)?;
    let _guard = app.claim(tr!("a instalação do mod {id}", id = id), &tr!("Feche o jogo antes de mexer nos mods."))?;
    let (tag, asset) = match entry.host.as_deref() {
        Some(host) => {
            let url = forge::releases_url(host, &entry.repo).ok_or_else(|| tr!("Site do mod não aceito."))?;
            forge::pick(&app.http, &app.cache_dir, &app.gh, &entry, host, &url).await?
        }
        None => match resolve::resolve(&app.gh, &entry.as_port(), Vendor::Unknown, None).await {
            Resolution::Ready(p) => (p.tag, p.asset),
            Resolution::Unavailable { reason, .. } => return Err(reason),
            Resolution::NoAsset { message } => return Err(message),
            Resolution::NoRelease => return Err(tr!("Este mod ainda não tem versão publicada.")),
            Resolution::Offline { .. } => return Err(tr!("Não foi possível conectar ao GitHub. Verifique sua internet.")),
        },
    };
    let name = asset.name.clone();
    if !mods::single_file(&name) || name.contains(['{', '}']) {
        return Err(tr!("O arquivo {name} não é um mod de um arquivo só.", name = name));
    }
    let file = install::downloads_dir().join(install::download_name(&format!("mod-{id}"), &tag, &name));
    install::download(&install::download_client(), &asset.url, &file, asset.size, |_, _| {}).await?;
    let (check, size, sha) = (file.clone(), asset.size, asset.sha256.clone());
    tokio::task::spawn_blocking(move || install::verify(&check, size, sha.as_deref())).await.map_err(|e| e.to_string())??;
    let key = format!("{port}/{id}");
    let old = app.settings().mods_here().get(&key).cloned();
    std::fs::create_dir_all(&target_dir).map_err(|e| install::io_message(&e))?;
    let target = target_dir.join(&name);
    let rels = [target.strip_prefix(&game).unwrap_or(&target).to_string_lossy().into_owned()];
    localmod::owner(&app.settings().mods_here(), &key, &rels)?;
    localmod::foreign_off(&game, &app.settings().mods_here(), &rels)?;
    // The person's own file with this name: only written over when it is the very same mod.
    let ours = old.as_ref().is_some_and(|o| o.file.eq_ignore_ascii_case(&rels[0]));
    if !ours && target.is_file() && install::sha256_file(&target).ok() != install::sha256_file(&file).ok() {
        let _ = std::fs::remove_file(&file);
        return Err(tr!("Já existe um arquivo {name} na pasta de mods que o launcher não instalou. Mude o nome dele ou tire da pasta e tente de novo.", name = name));
    }
    let copied = std::fs::copy(&file, &target).map_err(|e| install::io_message(&e));
    let _ = std::fs::remove_file(&file);
    copied?;
    let rel = target.strip_prefix(&game).unwrap_or(&target).to_string_lossy().into_owned();
    if let Some(old) = old {
        let _ = std::fs::remove_file(game.join(format!("{}{}", old.file, mods::OFF)));
        if !old.file.eq_ignore_ascii_case(&rel) {
            let _ = std::fs::remove_file(game.join(&old.file));
        }
    }
    let record = ModInstall { tag, file: rel, sha256: asset.sha256, off: false, extra: vec![], from_pc: None, configs: Default::default() };
    app.update(|s| s.record_mod(key, Some(record.clone())))?;
    Ok(record)
}

// Async: it asks whether the session ended, which can put the mods folder back (disk work).
#[tauri::command(async)]
fn mod_remove(app: State<App>, id: String, port: String) -> Res<()> {
    let _guard = app.claim(tr!("a remoção do mod {id}", id = id), &tr!("Feche o jogo antes de mexer nos mods."))?;
    let game = app.game_dir()?;
    let key = format!("{port}/{id}");
    if let Some(record) = app.settings().mods_here().get(&key) {
        for file in record.files() {
            localmod::remove(&game, file)?;
        }
    }
    app.update(|s| s.record_mod(key, None))
}

// Async: it asks whether the session ended, which can put the mods folder back (disk work).
#[tauri::command(async)]
fn mod_toggle(app: State<App>, id: String, port: String, on: bool) -> Res<()> {
    let _guard = app.claim(tr!("a troca do mod {id}", id = id), &tr!("Feche o jogo antes de mexer nos mods."))?;
    let game = app.game_dir()?;
    let key = format!("{port}/{id}");
    let mut record = app.settings().mods_here().get(&key).cloned().ok_or_else(|| tr!("Este mod não foi instalado pelo launcher."))?;
    let files: Vec<String> = profiles::there(&game, &record).cloned().collect();
    for (i, file) in files.iter().enumerate() {
        if let Err(e) = mods::switch(&game, file, on) {
            // All of the mod or none of it.
            for done in &files[..i] {
                let _ = mods::switch(&game, done, !on);
            }
            return Err(e);
        }
    }
    record.off = !on;
    app.update(|s| s.record_mod(key, Some(record)))
}

impl App {
    /// mods.json (static file, 1 h cache) and, only if the Mods page already fetched it, the Lab's
    /// author-declared ports: the port page never asks the Lab API by itself.
    async fn mod_facts(&self) -> (Vec<mods::Mod>, std::collections::BTreeMap<String, Vec<lab::ModRelease>>) {
        let catalog = cache::fetch(&self.http, &self.cache_dir, config::MODS_URL, 60 * 60, false, 16 << 20, |b| mods::parse(b).is_some())
            .await
            .ok()
            .and_then(|f| mods::parse(&f.body))
            .map(|c| c.mods)
            .unwrap_or_default();
        let declared = Some(self.manifest().lab)
            .filter(|on| *on)
            .and_then(|_| cache::read(&self.cache_dir, &format!("{}mods", config::LAB_API)))
            .and_then(|e| lab::parse_mods(&e.body))
            .unwrap_or_default();
        (catalog, declared)
    }

    fn compat(&self, facts: &(Vec<mods::Mod>, std::collections::BTreeMap<String, Vec<lab::ModRelease>>), id: &str, port: &str) -> mods::Compat {
        let works = facts.0.iter().find(|m| m.id == id).map(|m| m.works.as_slice()).unwrap_or(&[]);
        mods::compat(works, &mods::declared(facts.1.get(id).map(Vec::as_slice).unwrap_or(&[])), port)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModPreview {
    compat: mods::Compat,
    /// Where the file goes; `{version}` in the name is only known after reading the release.
    dest: String,
    replaces: bool,
    removes: Option<String>,
    note: String,
    /// The mod's site publishes no SHA-256 (GitLab, Codeberg): installed as "não verificado".
    unverified: bool,
}

/// What installing would do, shown before anything is downloaded.
#[tauri::command]
async fn mod_preview(app: State<'_, App>, id: String, port: String) -> Res<ModPreview> {
    let entry = app.manifest().mod_entry(&id).cloned().ok_or_else(|| tr!("Este mod não tem instalação pelo launcher. Veja no GitHub."))?;
    let (target_port, game, target_dir) = app.mods_target(&port)?;
    App::mod_fits(&target_port, &entry.asset)?;
    let dest = target_dir.join(entry.asset.replace("{version}", &tr!("<versão>")));
    let old = app.settings().mods_here().get(&format!("{port}/{id}")).cloned();
    let facts = app.mod_facts().await;
    Ok(ModPreview {
        compat: app.compat(&facts, &id, &port),
        replaces: dest.is_file(),
        removes: old.map(|o| game.join(&o.file)).filter(|o| o != &dest).map(|o| o.to_string_lossy().into_owned()),
        dest: dest.to_string_lossy().into_owned(),
        unverified: entry.host.is_some(),
        note: entry.note,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PortMod {
    id: String,
    name: String,
    tag: String,
    file: String,
    off: bool,
    compat: mods::Compat,
    from_pc: bool,
    files: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PortModsView {
    dir: Option<String>,
    files: usize,
    parked: bool,
    mods: Vec<PortMod>,
    /// Files of the mods folder the launcher did not put there.
    others: Vec<mods::Foreign>,
    profiles: Vec<ProfileView>,
    active: Option<String>,
    altered: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProfileView {
    name: String,
    on: usize,
    /// Names of the mods of the profile that are gone, and of the ones installed after it.
    missing: Vec<String>,
    fresh: Vec<String>,
}

impl App {
    fn foreign_mods(&self, port: &manifest::Port, game: &Path, dir: &Path) -> Vec<mods::Foreign> {
        let port_dir = game.join(&port.subdir);
        let shipped = install::recorded_files(&port_dir);
        let under = port.mods_dir.as_deref().unwrap_or_default().replace('\\', "/").to_ascii_lowercase();
        let mine = dir.to_string_lossy().to_lowercase();
        let installed = self.settings().mods_here();
        // Every mod the launcher wrote into this folder, whatever port it was recorded under.
        let ours = installed
            .values()
            .flat_map(|m| m.files())
            .map(|f| game.join(f))
            .filter(|p| p.parent().is_some_and(|d| d.to_string_lossy().to_lowercase() == mine))
            .filter_map(|p| Some(p.file_name()?.to_string_lossy().to_ascii_lowercase()))
            .chain(shipped.iter().filter_map(|f| f.strip_prefix(&under)?.strip_prefix('/')).map(str::to_string))
            .collect();
        mods::foreign(dir, &port.mods_accept, &ours)
    }
}

/// The mods this port has: the ones the launcher installed (with on/off and "works on") and how
/// many files the mods folder holds in all.
#[tauri::command]
async fn port_mods(app: State<'_, App>, id: String) -> Res<PortModsView> {
    let port = app.port(&id)?;
    let game = app.game_dir()?;
    let Some(dir) = port.mods_dir.as_deref().map(|d| game.join(&port.subdir).join(d.replace('/', "\\"))) else {
        return Ok(PortModsView { dir: None, files: 0, parked: false, mods: vec![], others: vec![], profiles: vec![], active: None, altered: false });
    };
    let settings = app.settings();
    let installed = settings.port_mods_here(&id);
    let saved = settings.profiles_here(&id);
    let facts = if installed.is_empty() && saved.list.is_empty() { Default::default() } else { app.mod_facts().await };
    let name_of = |mod_id: &str| installed.get(mod_id).and_then(|m| m.from_pc.clone()).unwrap_or_else(|| mod_name(&facts.0, mod_id));
    let profiles = saved
        .list
        .iter()
        .map(|p| {
            let (missing, fresh) = profiles::differences(&game, p, &installed);
            ProfileView {
                name: p.name.clone(),
                on: p.mods.iter().filter(|(id, on)| **on && !missing.contains(id)).count(),
                missing: missing.iter().map(|m| name_of(m)).collect(),
                fresh: fresh.iter().map(|m| name_of(m)).collect(),
            }
        })
        .collect();
    let altered = saved.altered(&installed);
    let mods = installed
        .into_iter()
        .map(|(mod_id, m)| PortMod {
            name: m.from_pc.clone().unwrap_or_else(|| mod_name(&facts.0, &mod_id)),
            from_pc: m.from_pc.is_some(),
            files: 1 + m.extra.len(),
            compat: app.compat(&facts, &mod_id, &id),
            id: mod_id,
            tag: m.tag,
            file: m.file,
            off: m.off,
        })
        .collect();
    Ok(PortModsView {
        files: std::fs::read_dir(&dir).map(|r| r.flatten().filter(|e| e.path().is_file()).count()).unwrap_or(0),
        parked: mods::parked(&dir).exists(),
        others: app.foreign_mods(&port, &game, &dir),
        dir: Some(dir.to_string_lossy().into_owned()),
        mods,
        profiles,
        active: saved.active,
        altered,
    })
}

/// On/off for a loadable file the launcher did not put in the mods folder. `name` must be one of
/// the listed ones, so no path comes from the screen.
#[tauri::command(async)]
fn port_file_toggle(app: State<App>, id: String, name: String, on: bool) -> Res<()> {
    let _guard = app.claim(tr!("a troca do arquivo {name}", name = name), &tr!("Feche o jogo antes de mexer nos mods."))?;
    let (port, game, dir) = app.mods_target(&id)?;
    if !app.foreign_mods(&port, &game, &dir).iter().any(|f| f.name == name) {
        return Err(tr!("Esse arquivo não está mais na pasta de mods."));
    }
    mods::switch(&dir, &name, on)
}

impl App {
    /// Changes the profiles of a port under the one-action-at-a-time rule.
    fn edit_profiles(&self, port: &str, change: impl FnOnce(&mut profiles::Profiles, &profiles::Installed) -> Res<()>) -> Res<()> {
        self.port(port)?;
        let _guard = self.claim(tr!("a mudança nos perfis de mods"), &tr!("Feche o jogo antes de mexer nos perfis."))?;
        let s = self.settings();
        let mut saved = s.profiles_here(port);
        change(&mut saved, &s.port_mods_here(port))?;
        self.update(|s| s.record_profiles(port, saved))
    }
}

#[tauri::command(async)]
fn profile_save(app: State<App>, id: String, name: String, replace: bool) -> Res<()> {
    app.edit_profiles(&id, |p, installed| p.save(&name, installed, replace))
}

#[tauri::command(async)]
fn profile_rename(app: State<App>, id: String, name: String, to: String) -> Res<()> {
    app.edit_profiles(&id, |p, _| p.rename(&name, &to))
}

#[tauri::command(async)]
fn profile_delete(app: State<App>, id: String, name: String) -> Res<()> {
    app.edit_profiles(&id, |p, _| p.delete(&name))
}

#[tauri::command(async)]
fn profile_apply(app: State<App>, id: String, name: String) -> Res<()> {
    let (_, game, dir) = app.mods_target(&id)?;
    let _guard = app.claim(tr!("a troca para o perfil {name}", name = name), &tr!("Feche o jogo antes de trocar de perfil."))?;
    if mods::parked(&dir).exists() {
        return Err(tr!("Os mods ainda estão guardados por uma partida sem mods. Feche o jogo e abra o launcher de novo."));
    }
    let s = app.settings();
    let mut saved = s.profiles_here(&id);
    let profile = saved.get(&name)?.clone();
    saved.active = Some(profile.name.clone());
    profiles::apply(&game, &profile, &s.port_mods_here(&id), |changed| {
        let mut settings = app.settings.lock().unwrap();
        let mut next = settings.clone();
        for (mod_id, record) in changed {
            next.record_mod(format!("{id}/{mod_id}"), Some(record.clone()));
        }
        next.record_profiles(&id, saved);
        next.save(&app.settings_path)?;
        *settings = next;
        Ok(())
    })
}

fn mod_name(catalog: &[mods::Mod], id: &str) -> String {
    catalog.iter().find(|x| x.id == id).map(|x| x.name.clone()).unwrap_or_else(|| id.strip_prefix("pc:").unwrap_or(id).to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PickedPort {
    id: String,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PickedMod {
    file: String,
    ports: Vec<PickedPort>,
}

/// "Instalar de um arquivo": the dialog runs here, so only a file the person chose is ever read.
#[tauri::command]
async fn modfile_pick(handle: AppHandle, app: State<'_, App>) -> Res<Option<PickedMod>> {
    use tauri_plugin_dialog::DialogExt;
    let manifest = app.manifest();
    let ports: Vec<PickedPort> = manifest
        .ports
        .iter()
        .filter(|p| p.mods_dir.is_some() && manifest.blocked(&p.id).is_none() && app.port_installed(p))
        .map(|p| PickedPort { id: p.id.clone(), name: p.name.clone() })
        .collect();
    if ports.is_empty() {
        return Err(tr!("Instale um port com pasta de mods antes."));
    }
    let picked = tokio::task::spawn_blocking(move || {
        let Some(picked) = handle.dialog().file().set_title(tr!("Instalar mod de um arquivo")).add_filter(tr!("Mod (.zip, .asi, .dll)"), &["zip", "asi", "dll"]).blocking_pick_file() else {
            return Ok(None);
        };
        let path = picked.into_path().map_err(|e| e.to_string())?;
        let sha = install::sha256_file(&path).map_err(|e| install::io_message(&e))?;
        Ok::<_, String>(Some((path, sha)))
    })
    .await
    .map_err(|e| e.to_string())??;
    let Some((path, sha)) = picked else { return Ok(None) };
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    *app.picked_mod.lock().unwrap() = Some((path, sha));
    Ok(Some(PickedMod { file, ports }))
}

struct LocalMod {
    path: PathBuf,
    package: localmod::Package,
    game: PathBuf,
    dir: PathBuf,
    key: String,
    old: Option<ModInstall>,
    sha: String,
}

impl App {
    /// The chosen file read again and checked against the port, for the preview and for the install.
    fn local_mod(&self, port_id: &str) -> Res<LocalMod> {
        let (path, sha) = self.picked_mod.lock().unwrap().clone().ok_or_else(|| tr!("Escolha o arquivo de novo."))?;
        if !install::sha256_file(&path).is_ok_and(|now| now == sha) {
            return Err(tr!("O arquivo mudou ou sumiu depois de escolhido. Escolha de novo."));
        }
        let (port, game, dir) = self.mods_target(port_id)?;
        let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let package = localmod::read(&path, &port.name, &port.mods_accept, &folder)?;
        let key = format!("{port_id}/{}", localmod::id_of(&path));
        let installs = self.settings().mods_here();
        let rels: Vec<String> = package.files.iter().map(|f| dir.join(&f.name).strip_prefix(&game).map(|r| r.to_string_lossy().into_owned()).unwrap_or_default()).collect();
        localmod::owner(&installs, &key, &rels)?;
        localmod::foreign_off(&game, &installs, &rels)?;
        Ok(LocalMod { old: installs.get(&key).cloned(), path, package, game, dir, key, sha })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LocalFile {
    dest: String,
    replaces: bool,
    /// Settings the person changed: theirs stays.
    keeps: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LocalPreview {
    name: String,
    files: Vec<LocalFile>,
    left_out: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LocalInstalled {
    name: String,
    /// Settings files left as the person had them.
    kept: Vec<String>,
}

#[tauri::command(async)]
fn modfile_preview(app: State<App>, port: String) -> Res<LocalPreview> {
    let m = app.local_mod(&port)?;
    let files = m
        .package
        .files
        .iter()
        .map(|f| {
            let dest = m.dir.join(&f.name);
            let keeps = dest.strip_prefix(&m.game).is_ok_and(|rel| localmod::edited(&m.game, m.old.as_ref(), &rel.to_string_lossy()));
            LocalFile { replaces: dest.is_file(), keeps, dest: dest.to_string_lossy().into_owned() }
        })
        .collect();
    Ok(LocalPreview { name: localmod::name_of(&m.path), files, left_out: m.package.left_out })
}

#[tauri::command(async)]
fn modfile_install(app: State<App>, port: String) -> Res<LocalInstalled> {
    let _guard = app.claim(tr!("a instalação do mod do PC"), &tr!("Feche o jogo antes de mexer nos mods."))?;
    let m = app.local_mod(&port)?;
    let done = localmod::install(&m.game, &m.dir, &m.package, m.old.as_ref())?;
    let kept = done.kept.iter().filter_map(|r| Path::new(r).file_name()).map(|n| n.to_string_lossy().into_owned()).collect();
    let mut rels = done.rels.into_iter();
    let name = localmod::name_of(&m.path);
    let file = rels.next().ok_or_else(|| tr!("O mod não tem nenhum arquivo."))?;
    let record = ModInstall { tag: "do PC".into(), file, sha256: Some(m.sha), off: false, extra: rels.collect(), from_pc: Some(name.clone()), configs: done.configs };
    app.update(|s| s.record_mod(m.key, Some(record)))?;
    Ok(LocalInstalled { name, kept })
}

impl App {
    /// What a session of `port` starts with: the mods the launcher installed and the chosen options.
    fn setup(&self, port: &str, no_mods: bool) -> since::Setup {
        let prefix = format!("{port}/");
        let s = self.settings();
        since::Setup {
            mods: s.mods_here().into_iter().filter_map(|(k, m)| Some((k.strip_prefix(&prefix)?.to_string(), since::ModState { tag: match &m.from_pc { Some(_) => m.sha256.iter().flat_map(|h| h.chars().take(8)).collect(), None => m.tag }, on: !m.off && !no_mods }))).collect(),
            options: s.options.get(port).cloned().unwrap_or_default(),
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "do", rename_all = "camelCase")]
enum Undo {
    /// The version kept on disk, without downloading.
    Rollback,
    Install { tag: String },
    Mod { id: String, on: bool },
    Option { key: String, value: Option<String> },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Difference {
    text: String,
    button: Option<String>,
    undo: Option<Undo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SinceView {
    changes: Vec<Difference>,
    offer_no_mods: bool,
}

/// For the crash block: what changed since the port last worked, with the way back for each.
#[tauri::command]
async fn crash_changes(app: State<'_, App>, id: String) -> Res<SinceView> {
    let port = app.port(&id)?;
    let game = app.game_dir()?;
    let install = app.settings().install(&id).cloned().ok_or_else(|| tr!("Instale o port primeiro."))?;
    let now = app.setup(&id, false);
    let mods_files = port.mods_dir.as_deref().map(|d| game.join(&port.subdir).join(d.replace('/', "\\"))).and_then(|d| std::fs::read_dir(d).ok()).is_some_and(|r| r.flatten().any(|e| e.path().is_file()));
    let (changes, offer_no_mods) = since::compare(&sessions::load(&sessions_path()), &id, &install.tag, &now, mods_files);
    let catalog = if changes.iter().any(|c| matches!(c, since::Change::Mod { .. })) { app.mod_facts().await.0 } else { vec![] };
    let kept = local_previous(&game, &port, &install);
    let records = app.settings().mods_here();
    let changes = changes
        .into_iter()
        .map(|c| match c {
            since::Change::Version { from, to } => {
                let undo = match kept.as_deref() == Some(from.as_str()) {
                    true => Some(Undo::Rollback),
                    // The version the person brought has no release to download.
                    false => (from != adopt::UNKNOWN).then(|| Undo::Install { tag: from.clone() }),
                };
                Difference { text: tr!("Versão do port: {from} → {to}.", from = from, to = to), button: undo.is_some().then(|| tr!("Voltar para a {from}", from = from)), undo }
            }
            since::Change::Mod { id: mod_id, what, from, to, on } => {
                let name = records.get(&format!("{id}/{mod_id}")).and_then(|m| m.from_pc.clone()).unwrap_or_else(|| mod_name(&catalog, &mod_id));
                let local = mod_id.starts_with("pc:");
                let text = match what {
                    "added" => tr!("Mod {name} foi instalado.", name = name),
                    "on" => tr!("Mod {name} foi ligado.", name = name),
                    "updated" => match (local, on) {
                        (true, true) => tr!("Mod {name} foi atualizado.", name = name),
                        (true, false) => tr!("Mod {name} foi atualizado e agora está desligado.", name = name),
                        (false, true) => tr!("Mod {name} foi atualizado de {from} para {to}.", name = name, from = from, to = to),
                        (false, false) => tr!("Mod {name} foi atualizado de {from} para {to} e agora está desligado.", name = name, from = from, to = to),
                    },
                    "off" => tr!("Mod {name} foi desligado.", name = name),
                    _ => tr!("Mod {name} foi removido.", name = name),
                };
                let back = match (what, on) {
                    ("removed", _) => None,
                    (_, true) => Some(false),
                    ("off", false) => Some(true),
                    _ => None,
                };
                Difference { text, button: back.map(|on| if on { tr!("Ligar") } else { tr!("Desligar") }), undo: back.map(|on| Undo::Mod { id: mod_id, on }) }
            }
            since::Change::Option { key, from, to } => {
                let option = port.options.iter().find(|o| o.key == key);
                let label = |v: &Option<String>| match v {
                    None => tr!("padrão do port"),
                    Some(v) => option.and_then(|o| o.values.iter().find(|c| &c.value == v)).map_or_else(|| v.clone(), |c| i18n::text(&c.label)),
                };
                Difference {
                    text: tr!("Opção {name}: {from} → {to}.", name = option.map_or_else(|| key.clone(), |o| i18n::text(&o.label)), from = label(&from), to = label(&to)),
                    button: option.map(|_| tr!("Voltar a opção")),
                    undo: option.map(|_| Undo::Option { key, value: from }),
                }
            }
        })
        .collect();
    Ok(SinceView { changes, offer_no_mods })
}

/// A shortcut asked for a port and the screen has not taken it yet: updates wait.
#[tauri::command]
fn play_pending(app: State<App>) -> bool {
    app.play.lock().unwrap().is_some()
}

/// The port a shortcut asked for, once. The id comes from the command line: only one in our list
/// passes, and the list is the published one, so a port taken out of it does not open by shortcut.
#[tauri::command]
async fn play_take(app: State<'_, App>) -> Res<Option<String>> {
    let Some(id) = app.play.lock().unwrap().take() else { return Ok(None) };
    app.load_manifest(false).await;
    app.shortcut_port(&id)?;
    Ok(Some(id))
}

impl App {
    fn shortcut_port(&self, id: &str) -> Res<manifest::Port> {
        if id == sixm::ID {
            return Err(tr!("O 6M abre pela página Servidores, não por atalho."));
        }
        self.port(id).map_err(|e| tr!("O atalho pede o port \"{id}\". {error}", id = id, error = e))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShortcutInfo {
    exe: String,
    args: String,
}

fn launcher_exe() -> Res<PathBuf> {
    std::env::current_exe().map_err(|e| tr!("Não foi possível achar o launcher: {error}", error = e))
}

/// Path and parameters to copy into Steam ("Adicionar um jogo não Steam"). Steam's files are not touched.
#[tauri::command]
fn shortcut_info(app: State<App>, id: String) -> Res<ShortcutInfo> {
    app.shortcut_port(&id)?;
    Ok(ShortcutInfo { exe: launcher_exe()?.to_string_lossy().into_owned(), args: shortcut::arguments(&id) })
}

#[tauri::command(async)]
fn shortcut_create(app: State<App>, id: String) -> Res<String> {
    let port = app.shortcut_port(&id)?;
    let lnk = shortcut::create(&shortcut::desktop()?, &port.name, &launcher_exe()?, &port.id)?;
    Ok(lnk.to_string_lossy().into_owned())
}

/// Left by a launcher update: the installer reopens with the same arguments, and an old `--play`
/// must not start the game again by itself.
fn after_update_mark() -> PathBuf {
    config::data_dir().join("apos-atualizar")
}

impl App {
    async fn lab<T>(&self, path: &str, ttl: u64, max: usize, parse: impl Fn(&[u8]) -> Option<T>) -> Res<Option<T>> {
        let on = self.manifest.lock().unwrap().0.lab;
        let got = lab::get(&self.http, &self.cache_dir, config::LAB_API, on, path, ttl, max, |b| parse(b).is_some())
            .await
            .map_err(portwatch_error)?;
        got.map(|f| parse(&f.body).ok_or_else(|| tr!("Dados guardados inválidos."))).transpose()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatsView {
    stats: Option<lab::Stats>,
    mine: Option<String>,
}

#[tauri::command]
async fn lab_stats(app: State<'_, App>, id: String) -> Res<Option<StatsView>> {
    if !lab::safe_id(&id) {
        return Err(tr!("Port inválido."));
    }
    let Some(stats) = app.lab(&format!("stats/{id}"), 30 * 60, 1 << 20, lab::parse_stats).await? else { return Ok(None) };
    let mine = match (&stats, app.system.gpu.as_deref()) {
        (Some(s), Some(gpu)) => lab::match_card(gpu, app.system.vram_gb, s.by_card.iter().map(|c| c.card.as_str())),
        _ => None,
    };
    Ok(Some(StatsView { stats, mine }))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EstimatesView {
    gpu: Option<String>,
    card: Option<String>,
    cpu: Option<String>,
    estimates: std::collections::BTreeMap<String, lab::Estimate>,
}

#[tauri::command]
async fn lab_estimates(app: State<'_, App>) -> Res<Option<EstimatesView>> {
    let Some(samples) = app.lab("samples", 6 * 3600, 4 << 20, lab::parse_samples).await? else { return Ok(None) };
    let sys = &app.system;
    let pc = lab::Pc { gpu: sys.gpu.as_deref(), vram_gb: sys.vram_gb, ram_gb: sys.ram_gb, cpu: sys.cpu.as_deref() };
    let estimates = samples.builds.iter().filter_map(|(id, rows)| Some((id.clone(), lab::estimate(&samples, rows, &pc)?))).collect();
    Ok(Some(EstimatesView {
        card: pc.gpu.and_then(|g| lab::match_card(g, pc.vram_gb, samples.gpus.iter().map(String::as_str))),
        cpu: pc.cpu.and_then(|c| lab::match_cpu(c, samples.cpus.iter().map(String::as_str))),
        gpu: sys.gpu.clone(),
        estimates,
    }))
}

#[tauri::command]
async fn lab_builds(app: State<'_, App>) -> Res<Option<lab::ComingList>> {
    let Some(mut list) = app.lab("builds", 30 * 60, 4 << 20, lab::parse_builds).await? else { return Ok(None) };
    let manifest = app.manifest();
    for b in &mut list.builds {
        b.in_launcher = manifest
            .ports
            .iter()
            .find(|p| p.id == b.id || b.repo.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(&p.repo)))
            .filter(|p| manifest.blocked(&p.id).is_none())
            .map(|p| p.id.clone());
    }
    Ok(Some(list))
}

#[tauri::command]
async fn lab_mods(app: State<'_, App>) -> Res<Option<std::collections::BTreeMap<String, Vec<lab::ModRelease>>>> {
    app.lab("mods", 60 * 60, 16 << 20, lab::parse_mods).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServersView {
    saved: u64,
    stale: bool,
    /// Only FasterMP: the list with every platform did not answer.
    partial: bool,
    featured: Vec<servers::Pinned>,
    servers: Vec<servers::Server>,
}

#[tauri::command]
async fn servers_load(app: State<'_, App>, force: bool) -> Res<ServersView> {
    let live = cache::fetch(&app.http, &app.cache_dir, config::SERVERS_LIVE_URL, 120, force, 4 << 20, |b| servers::parse_live(b).is_some()).await;
    // PortWatch down: FasterMP's own list, unless it is down too and an older full list is saved.
    let (fetched, partial) = match live {
        Ok(f) if !f.stale => (Ok(f), false),
        live => match (cache::fetch(&app.http, &app.cache_dir, config::SERVERS_URL, 60, force, 4 << 20, |b| servers::parse(b).is_some()).await, live) {
            (Ok(f), Err(_)) => (Ok(f), true),
            (Ok(f), Ok(_)) if !f.stale => (Ok(f), true),
            (_, live) => (live, false),
        },
    };
    let fetched = fetched.map_err(|e| match e {
        cache::FetchError::Offline => tr!("Sem conexão com a lista de servidores e nenhum dado guardado."),
        cache::FetchError::Invalid => tr!("A lista de servidores respondeu num formato que não conhecemos."),
    })?;
    let parse = if partial { servers::parse } else { servers::parse_live };
    let all = parse(&fetched.body).ok_or_else(|| tr!("Dados guardados inválidos."))?;
    let manifest = app.manifest();
    let blocked = |s: &servers::Server| manifest.blocked.iter().any(|b| s.is(&b.id));
    let featured: Vec<servers::Featured> = manifest.featured.iter().filter(|f| manifest.blocked(&f.key).is_none() && manifest.blocked(&f.fingerprint).is_none()).cloned().collect();
    let (featured, servers, log) = servers::pin(all.into_iter().filter(|s| !blocked(s)).collect(), &featured);
    if !log.is_empty() {
        use std::io::Write;
        let _ = std::fs::create_dir_all(config::data_dir().join("logs"));
        let path = config::data_dir().join("logs").join("servidores.log");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            for line in log {
                let _ = writeln!(f, "{} {line}", config::now());
            }
        }
    }
    Ok(ServersView { saved: fetched.saved, stale: fetched.stale, partial, featured, servers })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CardView {
    card: Option<tracker::Card>,
    stale: bool,
    report: Option<String>,
}

#[tauri::command]
async fn port_card(app: State<'_, App>, id: String) -> Res<CardView> {
    let repo = match app.manifest().port(&id) {
        Some(p) => p.repo.clone(),
        None => app.community(false).await.ok().and_then(|(c, _)| c.build(&id)?.repo.clone()).unwrap_or_default(),
    };
    let (tracker, stale) = app.tracker().await?;
    Ok(CardView { card: tracker.card(&id, &repo), stale, report: lab::report_url(&id) })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OutsideView {
    repo: Option<String>,
    unavailable: Option<String>,
}

#[tauri::command]
async fn port_outside(app: State<'_, App>, id: String) -> Res<OutsideView> {
    if let Some(b) = app.manifest().blocked(&id) {
        return Err(tr!("Este port foi retirado do launcher. {reason}", reason = b.reason));
    }
    let repo = app.community(false).await?.0.github_repo(&id);
    let unavailable = match &repo {
        Some(r) => resolve::gone(&app.gh, r).await,
        None => None,
    };
    Ok(OutsideView { repo, unavailable })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SixmView {
    installed: Option<String>,
    present: bool,
    latest: Option<String>,
    game_dir: bool,
}

#[tauri::command]
async fn sixm_view(app: State<'_, App>) -> Res<SixmView> {
    app.port(sixm::ID)?;
    let s = app.settings();
    let install = s.install(sixm::ID).cloned();
    let present = match (&install, s.game_dir.as_deref()) {
        (Some(i), Some(g)) => Path::new(g).join(&i.exe).is_file(),
        _ => false,
    };
    let url = sixm::update_url(sixm::SITE);
    let latest = cache::fetch(&sixm::client(), &app.cache_dir, &url, 900, false, 64 << 10, |b| sixm::build(b).is_some())
        .await
        .ok()
        .and_then(|f| sixm::build(&f.body))
        .filter(|b| install.as_ref().and_then(|i| sixm::build_of(&i.tag)).is_none_or(|have| *b >= have))
        .map(sixm::tag);
    Ok(SixmView { installed: install.map(|i| i.tag), present, latest, game_dir: s.game_dir.is_some() })
}

// Async: it asks whether the session ended, which can put the mods folder back (disk work).
#[tauri::command(async)]
fn sixm_open(app: State<App>) -> Res<()> {
    app.open_sixm()
}

impl App {
    fn open_sixm(&self) -> Res<()> {
        self.port(sixm::ID)?;
        // shortcut: só vê o 6M aberto por esta execução do launcher; procurar o processo pelo nome se um aberto por fora virar problema.
        if self.sixm.lock().unwrap().as_ref().is_some_and(|j| j.active() > 0) {
            return Err(tr!("O 6M já está aberto. Feche-o antes de abrir de novo."));
        }
        let _guard = self.claim(tr!("a abertura do 6M"), "")?;
        let install = self.settings().install(sixm::ID).cloned().ok_or_else(|| tr!("Instale o 6M primeiro."))?;
        let game = self.game_dir()?;
        let exe = game.join(&install.exe);
        let dir = exe.parent().ok_or_else(|| tr!("Pasta do 6M inválida."))?;
        // Same check as a port: an exe or library swapped since install is not opened.
        if let Some(changed) = launch::exe_changed(&exe, install.exe_sha256.as_deref()).or_else(|| launch::files_changed(&game.join(sixm::SUBDIR))) {
            return Err(tr!("{changed} Em Servidores, instale o 6M de novo.", changed = changed));
        }
        let child = std::process::Command::new(&exe).current_dir(dir).spawn().map_err(|e| install::io_message(&e))?;
        *self.sixm.lock().unwrap() = launch::Job::new().filter(|j| j.assign(&child));
        Ok(())
    }
}

/// The notes of these updates were read (or dismissed).
#[tauri::command(async)]
fn notes_seen(app: State<App>, ids: Vec<String>) -> Res<()> {
    app.update(|s| s.update_notes.retain(|id, _| !ids.contains(id)))
}

/// A port installed here, as "6M neste port" needs it.
struct SixmTarget {
    port: manifest::Port,
    game: PathBuf,
    dir: PathBuf,
    exe: PathBuf,
    engine: Option<PathBuf>,
}

impl App {
    fn sixm_target(&self, id: &str) -> Res<SixmTarget> {
        let port = self.port(id)?;
        if id == sixm::ID || !self.port_installed(&port) {
            return Err(tr!("Instale o port primeiro."));
        }
        let game = self.game_dir()?;
        let dir = game.join(&port.subdir);
        let exe = game.join(&self.settings().install(id).ok_or_else(|| tr!("Instale o port primeiro."))?.exe);
        let engine = sixm_port::engine(&dir, &exe, port.launch.args.iter().any(|a| a.contains("{gameExe}")));
        Ok(SixmTarget { port, game, dir, exe, engine })
    }

    /// The downloaded 6M program, unchanged since its install; `None` until it is downloaded.
    fn sixm_program(&self, game: &Path) -> Res<Option<PathBuf>> {
        let Some(install) = self.settings().install(sixm::ID).cloned() else { return Ok(None) };
        let exe = game.join(&install.exe);
        if !exe.is_file() {
            return Ok(None);
        }
        if let Some(changed) = launch::exe_changed(&exe, install.exe_sha256.as_deref()).or_else(|| launch::files_changed(&game.join(sixm::SUBDIR))) {
            return Err(tr!("{changed} Em Servidores, instale o 6M de novo.", changed = changed));
        }
        Ok(Some(exe))
    }

    /// Asks the 6M program where it would work in this port; changes nothing.
    fn sixm_check(&self, t: &SixmTarget, engine: &Path, program: &Path) -> Res<(sixm_port::Checked, PathBuf)> {
        let game_exe = game::game_exe(&t.game).ok_or_else(|| tr!("A pasta do jogo não tem o game_scarlett_master.exe."))?;
        let profile = sixm_port::profile(&config::data_dir().join("6m"), &game_exe)?;
        let done = sixm_port::run(program, &sixm_port::args(engine, &profile, "--check"), sixm_port::CHECK_LIMIT)?;
        Ok((sixm_port::check(&done, engine), profile))
    }

    fn sixm_closed(&self, t: &SixmTarget) -> Res<()> {
        if self.sixm.lock().unwrap().as_ref().is_some_and(|j| j.active() > 0) {
            return Err(tr!("O 6M está aberto. Feche-o antes."));
        }
        if sixm_port::running(&t.exe) || t.engine.as_deref().is_some_and(sixm_port::running) {
            return Err(tr!("O {name} está aberto. Feche-o antes.", name = t.port.name));
        }
        Ok(())
    }

    fn sixm_port_status(&self, id: &str) -> Res<sixm_port::View> {
        let t = self.sixm_target(id)?;
        let Some(engine) = t.engine.clone() else {
            let mut view = sixm_port::view(&t.dir, &t.exe, None);
            view.status = sixm_port::Status::NoEngine;
            return Ok(view);
        };
        let checked = match self.sixm_program(&t.game) {
            Ok(Some(program)) => Some(self.sixm_check(&t, &engine, &program).map_or_else(sixm_port::Checked::Failed, |c| c.0)),
            Ok(None) => None,
            Err(e) => Some(sixm_port::Checked::Failed(e)),
        };
        Ok(sixm_port::view(&t.dir, &engine, checked.as_ref()))
    }

    /// `Ok(Some(remark))`: it ran well, with something the person should know.
    fn sixm_port_put(&self, id: &str) -> Res<Option<String>> {
        let t = self.sixm_target(id)?;
        let _guard = self.claim(tr!("a instalação do 6M no {name}", name = t.port.name), &tr!("Feche o jogo antes de instalar o 6M."))?;
        self.sixm_closed(&t)?;
        let engine = t.engine.clone().ok_or_else(|| tr!("Não sabemos qual programa deste port é o motor. O 6M não foi instalado."))?;
        let program = self.sixm_program(&t.game)?.ok_or_else(|| tr!("Baixe o 6M primeiro."))?;
        let (checked, profile) = self.sixm_check(&t, &engine, &program)?;
        let plan = match checked {
            sixm_port::Checked::Ready(plan) => plan,
            sixm_port::Checked::NoLoader => return Err(tr!("Este port não carrega mods: o 6M não roda nele.")),
            sixm_port::Checked::Failed(why) => return Err(why),
        };
        let before = sixm_port::present(&plan);
        let done = sixm_port::run(&program, &sixm_port::args(&engine, &profile, "--install-only"), sixm_port::INSTALL_LIMIT);
        // Recorded even after a failure: one file may have gone in.
        sixm_port::record(&plan, before)?;
        let done = done?;
        if !done.ok {
            return Err(sixm_port::explain(&done.err));
        }
        Ok(sixm_port::remark(&done))
    }

    fn sixm_port_take(&self, id: &str) -> Res<()> {
        let t = self.sixm_target(id)?;
        let _guard = self.claim(tr!("a remoção do 6M do {name}", name = t.port.name), &tr!("Feche o jogo antes de tirar o 6M."))?;
        self.sixm_closed(&t)?;
        let engine = t.engine.clone().unwrap_or_else(|| t.exe.clone());
        let checked = match (&t.engine, self.sixm_program(&t.game)) {
            (Some(engine), Ok(Some(program))) => self.sixm_check(&t, engine, &program).ok().map(|c| c.0),
            _ => None,
        };
        let plan = match &checked {
            Some(sixm_port::Checked::Ready(plan)) => Some(plan),
            _ => None,
        };
        sixm_port::remove(&sixm_port::folders(&t.dir, &engine, plan))
    }
}

#[tauri::command(async)]
fn sixm_port_view(app: State<App>, id: String) -> Res<sixm_port::View> {
    app.sixm_port_status(&id)
}

#[tauri::command(async)]
fn sixm_port_install(app: State<App>, id: String) -> Res<Option<String>> {
    app.sixm_port_put(&id)
}

#[tauri::command(async)]
fn sixm_port_remove(app: State<App>, id: String) -> Res<()> {
    app.sixm_port_take(&id)
}

/// `Ok(Some(message))` means the port's exe changed since install and nothing was opened; the
/// screen offers to repair or to open anyway (`force`).
#[tauri::command]
async fn port_launch(app: State<'_, App>, id: String, force: Option<bool>, no_mods: Option<bool>) -> Res<Option<String>> {
    let port = app.port(&id)?;
    let game_dir = app.game_dir()?;
    // Held until the session is recorded: no install can start while the saves are backed up.
    let _guard = app.claim(tr!("a abertura do {name}", name = port.name), "")?;
    let blocking: Vec<String> = game::check(&game_dir).into_iter().filter(|i| i.blocking).map(|i| i.text).collect();
    if !blocking.is_empty() {
        return Err(blocking.join(" "));
    }
    let install = app.settings().install(&id).cloned().ok_or_else(|| tr!("Instale o port antes de jogar."))?;
    if force != Some(true) {
        let (exe, sha, dir) = (game_dir.join(&install.exe), install.exe_sha256.clone(), game_dir.join(&port.subdir));
        if let Some(changed) = tokio::task::spawn_blocking(move || launch::exe_changed(&exe, sha.as_deref()).or_else(|| launch::files_changed(&dir))).await.map_err(|e| e.to_string())? {
            return Ok(Some(changed));
        }
    }
    let (backup_dir, backup_port, keep) = (game_dir.clone(), port.clone(), app.backup_keep());
    // A failed backup (full disk) does not keep the person from playing; the save screen shows the last one.
    let _ = tokio::task::spawn_blocking(move || match saves_dir(&backup_dir, &backup_port) {
        Some(dir) => saves::backup(&dir, &backups_dir(&backup_port.id), "jogar", false, config::now(), keep).map(drop),
        None => Ok(()),
    })
    .await;
    let plan = app.plan(&port, &game_dir, &install)?;
    let setup = app.setup(&id, no_mods == Some(true));
    let mods_dir = port.mods_dir.as_deref().map(|d| game_dir.join(&port.subdir).join(d.replace('/', "\\")));
    let parked = match (no_mods == Some(true), mods_dir) {
        (true, Some(dir)) => mods::park(&dir)?.then_some(dir),
        _ => None,
    };
    let (child, job) = match launch::spawn(&plan, &log_path(&id)) {
        Ok(started) => started,
        Err(e) => {
            if let Some(dir) = &parked {
                let _ = mods::unpark(dir);
            }
            return Err(e);
        }
    };
    let running = Running { id: id.clone(), child, job, code: None, stopped: false, tag: install.tag.clone(), started: config::now(), parked, setup, ram_peak: 0 };
    *app.child.lock().unwrap() = Some(running);
    app.presence(Some(port.name.clone()));
    app.update(|s| s.selected = Some(id))?;
    Ok(None)
}

impl App {
    fn plan(&self, port: &manifest::Port, game_dir: &Path, install: &Install) -> Res<launch::Plan> {
        let data = config::data_dir().join("ports").join(&port.id);
        let chosen = self.settings().options.get(&port.id).cloned().unwrap_or_default();
        launch::plan(port, game_dir, &install.exe, &data, &self.manifest().env_prefixes(), std::env::vars().map(|(k, _)| k), &chosen)
            .ok_or_else(|| tr!("A pasta do jogo não tem o game_scarlett_master.exe."))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CommandView {
    options: Vec<manifest::LaunchOption>,
    chosen: std::collections::BTreeMap<String, String>,
    /// The exact line and variables "Jogar" runs; none until the port is installed.
    text: Option<String>,
}

/// "Recomendado para este PC" for the first-run assistant. The Lab samples are read only when the
/// assistant reaches this step (and only with the Lab on), never at launcher start.
#[tauri::command]
async fn recommend(app: State<'_, App>) -> Res<Option<recommend::Pick>> {
    let (catalog, _) = app.community(false).await?;
    let sys = &app.system;
    let pc = lab::Pc { gpu: sys.gpu.as_deref(), vram_gb: sys.vram_gb, ram_gb: sys.ram_gb, cpu: sys.cpu.as_deref() };
    let estimates = match app.lab("samples", 6 * 3600, 4 << 20, lab::parse_samples).await {
        Ok(Some(samples)) => samples.builds.iter().filter_map(|(id, rows)| Some((id.clone(), lab::estimate(&samples, rows, &pc)?))).collect(),
        _ => Default::default(),
    };
    let manifest = app.manifest();
    let installable = |id: &str| manifest.blocked(id).is_none() && manifest.port(id).is_some_and(|p| p.state == manifest::State::Ok && !p.down);
    let mine = recommend::Pc { vendor: app.vendor(), vram_gb: sys.vram_gb, ram_gb: sys.ram_gb };
    Ok(recommend::recommend(&catalog.builds, installable, &mine, &estimates))
}

#[tauri::command(async)]
fn wizard_done(app: State<App>, done: bool) -> Res<()> {
    app.update(|s| s.wizard_done = done)
}

/// "Checar meu PC": Windows, video card, memory and disks, read only.
#[tauri::command]
async fn pc_check(app: State<'_, App>) -> Res<Vec<system::Check>> {
    // The memory each port asks for is PortWatch's figure; without it the check only shows the numbers.
    let catalog = app.community(false).await.ok().map(|(c, _)| c);
    let manifest = app.manifest();
    let s = app.settings();
    let installs = s.game_dir.as_deref().and_then(|d| s.installs.get(&settings::game_key(d)));
    let installed: Vec<&manifest::Port> = manifest.ports.iter().filter(|p| installs.is_some_and(|i| i.contains_key(&p.id))).collect();
    let asked = if installed.is_empty() { manifest.ports.iter().collect() } else { installed };
    let need = catalog.and_then(|c| asked.iter().filter_map(|p| Some((c.build(&p.id)?.ram_gb?, p.name.clone()))).max_by(|a, b| a.0.total_cmp(&b.0)));
    let package = installs.and_then(|i| i.iter().filter(|(id, _)| *id != sixm::ID).map(|(_, i)| i.size).max());
    let game = s.game_dir.map(PathBuf::from);
    tokio::task::spawn_blocking(move || {
        let mut facts = system::facts();
        facts.need = need;
        facts.package = package;
        system::resources(&mut facts, game.as_deref());
        system::checks(&facts)
    })
    .await
    .map_err(|e| e.to_string())
}

// Async: o plano confere o exe na pasta do jogo, que pode ser um disco lento ou desconectado.
#[tauri::command(async)]
fn port_command(app: State<App>, id: String) -> Res<CommandView> {
    let port = app.port(&id)?;
    let s = app.settings();
    let text = match (s.install(&id), app.game_dir()) {
        (Some(install), Ok(game)) => app.plan(&port, &game, install).ok().map(|p| p.text()),
        _ => None,
    };
    Ok(CommandView { chosen: s.options.get(&id).cloned().unwrap_or_default(), options: port.options, text })
}

/// `value: None` goes back to the port's own default.
#[tauri::command(async)]
fn set_option(app: State<App>, id: String, key: String, value: Option<String>) -> Res<CommandView> {
    let port = app.port(&id)?;
    let option = port.options.iter().find(|o| o.key == key).ok_or_else(|| tr!("Opção desconhecida."))?;
    if value.as_deref().is_some_and(|v| !option.values.iter().any(|c| c.value == v)) {
        return Err(tr!("Valor fora da lista documentada pelo autor."));
    }
    app.update(|s| {
        let mine = s.options.entry(id.clone()).or_default();
        match value {
            Some(v) => mine.insert(key, v),
            None => mine.remove(&key),
        };
    })?;
    port_command(app, id)
}

fn log_path(id: &str) -> PathBuf {
    config::data_dir().join("logs").join(format!("{id}.log"))
}

fn read_from(path: &Path, from: u64, max: u64) -> (String, u64) {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return (String::new(), 0) };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    // A new session truncates the log: start again from its end.
    let start = if from > len { len.saturating_sub(max) } else { from.max(len.saturating_sub(max)) };
    let mut bytes = Vec::new();
    let _ = f.seek(SeekFrom::Start(start)).and_then(|_| f.read_to_end(&mut bytes));
    (String::from_utf8_lossy(&bytes).into_owned(), start + bytes.len() as u64)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ExitView {
    id: String,
    code: Option<String>,
    advice: Option<crash::Advice>,
}

/// How the last session ended, once: only when it failed (exit code other than 0).
// Async: it asks whether the session ended, which can put the mods folder back (disk work).
#[tauri::command(async)]
fn port_exit(app: State<App>) -> Option<ExitView> {
    app.playing();
    let (id, code) = app.last_exit.lock().unwrap().take()?;
    let code = code.filter(|c| *c != 0)?;
    let (tail, _) = read_from(&log_path(&id), u64::MAX, 64 << 10);
    Some(ExitView { advice: crash::explain(Some(code), &tail), code: Some(crash::code_text(code)), id })
}

/// The session that just ended, once, for the summary shown when the port closes.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionEnd {
    #[serde(flatten)]
    session: sessions::Session,
    report: Option<String>,
}

// Async: it asks whether the session ended, which can put the mods folder back (disk work).
#[tauri::command(async)]
fn session_last(app: State<App>) -> Option<SessionEnd> {
    app.playing();
    let session = app.last_session.lock().unwrap().take()?;
    let report = app.manifest().lab.then(|| lab::report_url(&session.port)).flatten();
    Some(SessionEnd { session, report })
}

#[tauri::command(async)]
fn sessions_view(id: String) -> sessions::History {
    sessions::history(&sessions::load(&sessions_path()), &id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LogChunk {
    text: String,
    next: u64,
}

/// The port's output from byte `from` on (the last 32 KB at most), for the live log.
#[tauri::command(async)]
fn port_log(app: State<App>, id: String, from: Option<u64>) -> Res<LogChunk> {
    app.port(&id)?;
    let (text, next) = read_from(&log_path(&id), from.unwrap_or(u64::MAX), 32 << 10);
    Ok(LogChunk { text, next })
}

/// Zips the launcher and port logs with a PC summary, without personal data, and shows the file.
#[tauri::command]
async fn logs_pack(app: State<'_, App>) -> Res<String> {
    let s = app.settings();
    let sys = &app.system;
    let gb = |v: Option<f64>| v.map(|g| format!("{g:.1} GB")).unwrap_or("?".into());
    let mut summary = vec![
        format!("ImagicTheLauncher {}", config::VERSION),
        format!("Windows: {}", system::windows_name().unwrap_or("?".into())),
        tr!("Placa: {gpu} ({vendor}), memória de vídeo {vram}", gpu = sys.gpu.as_deref().unwrap_or("?"), vendor = format!("{:?}", app.vendor()), vram = gb(sys.vram_gb)),
        tr!("Processador: {cpu}", cpu = sys.cpu.as_deref().unwrap_or("?")),
        format!("RAM: {}", gb(sys.ram_gb)),
        tr!("Pasta do jogo: {path}", path = s.game_dir.as_ref().cloned().unwrap_or_else(|| tr!("não escolhida"))),
    ];
    if let Some(dir) = s.game_dir.as_deref() {
        let dir = PathBuf::from(dir);
        summary.push(tr!("Versão do jogo: {version}", version = game::copy_info(&dir).and_then(|c| c.version).unwrap_or("?".into())));
        let issues = tokio::task::spawn_blocking(move || game::check(&dir)).await.map_err(|e| e.to_string())?;
        summary.extend(issues.into_iter().map(|i| tr!("Aviso da pasta: {text}", text = i.text)));
    }
    for (id, i) in s.game_dir.as_deref().and_then(|d| s.installs.get(&settings::game_key(d))).into_iter().flatten() {
        summary.push(tr!("Port {id}: {tag} ({exe}, {asset}, pacote {variant})", id = id, tag = i.tag, exe = i.exe, asset = i.asset, variant = i.variant));
    }
    summary.push(tr!("Abertos agora: {ports}", ports = app.playing().unwrap_or_else(|| tr!("nenhum"))));
    let text = summary.join("\n");
    let out = tokio::task::spawn_blocking(move || {
        support::pack(&config::data_dir().join("logs"), &text, &config::data_dir().join("suporte"), &support::Private::from_env(), config::now())
    })
    .await
    .map_err(|e| e.to_string())??;
    let _ = tauri_plugin_opener::reveal_item_in_dir(&out);
    Ok(out.to_string_lossy().into_owned())
}

/// Onde está o arquivo de teclas deste port; `None` para os que não têm formato documentado.
fn keys_of(app: &App, id: &str) -> Res<Option<(keys::Keys, PathBuf)>> {
    let port = app.port(id)?;
    let dir = app.game_dir()?.join(&port.subdir);
    Ok(port.keys.and_then(|k| k.file(&dir, |v| std::env::var(v).ok()).map(|f| (k, f))))
}

#[tauri::command(async)]
fn keys_view(app: State<App>, id: String) -> Res<Option<keys::View>> {
    Ok(keys_of(&app, &id)?.map(|(k, file)| shared_keys(&app, &id, keys::view(&k, &file))))
}

/// Names the other installed ports that read the same key file: a change here is a change there.
fn shared_keys(app: &App, id: &str, mut view: keys::View) -> keys::View {
    let others = app.manifest().ports.into_iter().filter(|p| p.id != id && p.keys.is_some() && app.port_installed(p));
    view.shared = others
        .filter(|p| keys_of(app, &p.id).ok().flatten().is_some_and(|(_, f)| f.to_string_lossy().eq_ignore_ascii_case(&view.path)))
        .map(|p| p.name)
        .collect();
    view
}

#[tauri::command(async)]
fn keys_change(app: State<App>, id: String, change: keys::Change) -> Res<keys::View> {
    let name = app.port(&id)?.name;
    let _guard = app.claim(tr!("a troca de teclas do {name}", name = &name), &tr!("Feche o jogo antes de mudar as teclas."))?;
    let (k, file) = keys_of(&app, &id)?.ok_or_else(|| tr!("Este port não tem editor de teclas."))?;
    // Opened outside the launcher, the port writes its own copy back when it closes.
    let open = app.settings().install(&id).is_some_and(|i| app.game_dir().is_ok_and(|g| sixm_port::running(&g.join(&i.exe))));
    if open {
        return Err(tr!("O {name} está aberto. Feche o port antes de mudar as teclas.", name = name));
    }
    keys::change(&k, &file, &change)?;
    Ok(shared_keys(&app, &id, keys::view(&k, &file)))
}

#[tauri::command(async)]
fn saves_progress(app: State<App>, id: String) -> Res<Option<savehead::Progress>> {
    let port = app.port(&id)?;
    Ok(saves_dir(&app.game_dir()?, &port).and_then(|dir| savehead::latest(&dir)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SavesView {
    known: bool,
    dir: Option<String>,
    exists: bool,
    shared: Vec<String>,
    backups: Vec<saves::Backup>,
    keep: u32,
}

// Async: lê a pasta de saves e a de backups.
#[tauri::command(async)]
fn saves_view(app: State<App>, id: String) -> Res<SavesView> {
    let port = app.port(&id)?;
    let game_dir = app.game_dir()?;
    let dir = saves_dir(&game_dir, &port);
    let manifest = app.manifest();
    let shared = match &dir {
        Some(d) => manifest
            .ports
            .iter()
            .filter(|p| p.id != id && saves_dir(&game_dir, p).is_some_and(|o| o.to_string_lossy().eq_ignore_ascii_case(&d.to_string_lossy())))
            .map(|p| p.name.clone())
            .collect(),
        None => vec![],
    };
    Ok(SavesView {
        known: !port.saves.is_empty(),
        exists: dir.as_ref().is_some_and(|d| d.is_dir()),
        dir: dir.map(|d| d.to_string_lossy().into_owned()),
        shared,
        backups: saves::list(&backups_dir(&id)),
        keep: app.backup_keep() as u32,
    })
}

#[tauri::command]
async fn saves_backup(app: State<'_, App>, id: String) -> Res<Option<saves::Backup>> {
    let port = app.port(&id)?;
    let dir = saves_dir(&app.game_dir()?, &port).ok_or_else(|| tr!("Não sabemos onde este port guarda os saves."))?;
    // Never in the middle of a restore (it would zip a half-swapped folder) nor while the game writes.
    let _guard = app.claim(tr!("o backup dos saves do {name}", name = port.name), &tr!("Feche o jogo antes de fazer o backup dos saves."))?;
    let keep = app.backup_keep();
    tokio::task::spawn_blocking(move || saves::backup(&dir, &backups_dir(&id), "manual", true, config::now(), keep)).await.map_err(|e| e.to_string())?
}

#[tauri::command(async)]
fn saves_label(app: State<App>, id: String, name: String, label: String) -> Res<()> {
    app.port(&id)?;
    let _guard = app.claim(tr!("o nome do backup"), &tr!("Feche o jogo antes de dar nome a um backup."))?;
    saves::set_label(&backups_dir(&id), &name, &label)
}

/// Restores a backup, after backing up the current saves (so a restore can be undone).
#[tauri::command]
/// `true` when the saves already there went to a "restaurar" backup first (there may be none).
async fn saves_restore(app: State<'_, App>, id: String, name: String) -> Res<bool> {
    let port = app.port(&id)?;
    if !saves::safe_name(&name) {
        return Err(tr!("Backup inválido."));
    }
    let _guard = app.claim(tr!("a restauração dos saves do {name}", name = port.name), &tr!("Feche o jogo antes de restaurar os saves."))?;
    let game_dir = app.game_dir()?;
    let dir = saves_dir(&game_dir, &port).ok_or_else(|| tr!("Não sabemos onde este port guarda os saves."))?;
    let keep = app.backup_keep();
    let protected = protected_dirs(&game_dir, &port);
    tokio::task::spawn_blocking(move || {
        let backups = backups_dir(&id);
        let file = backups.join(&name);
        if !file.is_file() {
            return Err(tr!("Esse backup não existe mais."));
        }
        // One more slot so the safety copy never pushes out the backup being restored.
        let kept = saves::backup(&dir, &backups, "restaurar", true, config::now(), keep + 1)?.is_some();
        saves::restore(&file, &dir, &protected, config::now()).map(|()| kept)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn saves_import(handle: AppHandle, app: State<'_, App>, id: String) -> Res<Option<saves::Backup>> {
    use tauri_plugin_dialog::DialogExt;
    let port = app.port(&id)?;
    let _guard = app.claim(tr!("a importação de saves do {name}", name = port.name), &tr!("Feche o jogo antes de importar saves."))?;
    let keep = app.backup_keep();
    tokio::task::spawn_blocking(move || {
        let Some(picked) = handle.dialog().file().set_title(tr!("Importar backup de saves")).add_filter(tr!("Backup de saves"), &["zip"]).blocking_pick_file() else {
            return Ok(None);
        };
        let path = picked.into_path().map_err(|e| e.to_string())?;
        saves::import(&path, &backups_dir(&id), config::now(), keep).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn saves_export(handle: AppHandle, app: State<'_, App>, id: String, name: String) -> Res<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    app.port(&id)?;
    if !saves::safe_name(&name) {
        return Err(tr!("Backup inválido."));
    }
    tokio::task::spawn_blocking(move || {
        let file = backups_dir(&id).join(&name);
        let Some(picked) = handle.dialog().file().set_title(tr!("Exportar backup de saves")).set_file_name(format!("saves-{id}-{name}")).add_filter(tr!("Backup de saves"), &["zip"]).blocking_save_file() else {
            return Ok(None);
        };
        let to = picked.into_path().map_err(|e| e.to_string())?;
        std::fs::copy(&file, &to).map_err(|e| install::io_message(&e))?;
        Ok(Some(to.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command(async)]
fn set_backup_keep(app: State<App>, keep: u32) -> Res<u32> {
    let keep = keep.clamp(1, 100);
    app.update(|s| s.backup_keep = Some(keep))?;
    for port in app.manifest().ports {
        saves::prune(&backups_dir(&port.id), keep as usize);
    }
    Ok(keep)
}

/// Closes the port session: the port, the game and anything else they opened.
// Async: espera o lock do processo, que `playing()` segura enquanto grava a sessão que terminou.
#[tauri::command(async)]
fn port_stop(app: State<App>) -> Res<()> {
    let mut slot = app.child.lock().unwrap();
    let r = slot.as_mut().ok_or_else(|| tr!("Nenhum port aberto pelo launcher."))?;
    r.stopped = true;
    if !r.job.as_ref().is_some_and(|j| j.terminate()) {
        r.child.kill().map_err(|e| install::io_message(&e))?;
    }
    Ok(())
}

// Async: it asks whether the session ended, which can put the mods folder back (disk work).
#[tauri::command(async)]
fn playing(app: State<App>) -> Option<String> {
    app.playing()
}

/// Lists every copy of the game; with no folder chosen yet and only one copy, it is chosen.
#[tauri::command]
async fn game_detect(app: State<'_, App>) -> Res<Vec<game::Copy>> {
    let found = tokio::task::spawn_blocking(game::detect).await.map_err(|e| e.to_string())?;
    if let [only] = found.as_slice() {
        if app.settings().game_dir.is_none() {
            app.update(|s| s.game_dir = Some(only.dir.clone()))?;
        }
    }
    Ok(found)
}

#[tauri::command]
async fn game_choose(app: State<'_, App>, path: String) -> Res<game::Choice> {
    // Held while the folders are read and the choice saved: an install cannot start in between and
    // write its record under the old folder.
    let _guard = app.claim(tr!("a troca da pasta do jogo"), &tr!("Feche o jogo antes de trocar a pasta do jogo."))?;
    let choice = tokio::task::spawn_blocking(move || game::choose(Path::new(&path))).await.map_err(|e| e.to_string())?;
    if let Some(dir) = &choice.dir {
        app.update(|s| s.game_dir = Some(dir.clone()))?;
    }
    Ok(choice)
}

#[tauri::command]
async fn game_check(app: State<'_, App>) -> Res<Vec<game::Issue>> {
    let dir = app.game_dir()?;
    tokio::task::spawn_blocking(move || game::check(&dir)).await.map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn set_vendor(app: State<App>, vendor: Option<Vendor>) -> Res<Vendor> {
    app.update(|s| s.vendor = vendor)?;
    Ok(app.vendor())
}

// Async: it asks whether the session ended, which can put the mods folder back (disk work).
#[tauri::command(async)]
fn set_discord(app: State<App>, on: bool) -> Res<()> {
    app.update(|s| s.discord = Some(on))?;
    match on {
        true => app.refresh_presence(),
        // The presence thread can hold the pipe while Discord hangs: never wait for it here.
        false => discord::clear(&app.discord),
    }
    Ok(())
}

#[tauri::command(async)]
fn select_port(app: State<App>, id: String) -> Res<()> {
    app.update(|s| s.selected = Some(id))
}

#[tauri::command(async)]
fn set_gamepad(app: State<App>, on: bool) -> Res<()> {
    app.update(|s| s.gamepad = Some(on))
}

#[tauri::command(async)]
fn set_auto_update(app: State<App>, on: bool) -> Res<()> {
    app.update(|s| s.auto_update = Some(on))
}

/// Follows or stops following a port (also one only on the PortWatch). Stopping forgets the version
/// seen, so following again never announces an old one.
#[tauri::command(async)]
fn set_follow(app: State<App>, id: String, on: bool) -> Res<()> {
    if id.is_empty() || id.len() > 100 || !id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        return Err(tr!("Port inválido."));
    }
    app.update(|s| {
        s.following.retain(|f| f != &id);
        s.seen_tags.remove(&id);
        if on {
            s.following.push(id);
        }
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Released {
    id: String,
    name: String,
    tag: String,
}

/// New versions of the followed ports of our list, read through the same cached resolver as the
/// port page (no extra GitHub calls). Ports only on the PortWatch have no release we read.
#[tauri::command]
async fn follow_check(handle: AppHandle, app: State<'_, App>) -> Res<Vec<Released>> {
    let following = app.settings().following;
    let mut found = Vec::new();
    for port in app.manifest().ports.into_iter().filter(|p| following.contains(&p.id)) {
        if app.port(&port.id).is_err() {
            continue;
        }
        if let Resolution::Ready(picked) = resolve::resolve(&app.gh, &port, app.vendor(), None).await {
            found.push((port.id.clone(), picked.tag.clone()));
        }
    }
    let mut fresh = Vec::new();
    app.update(|s| fresh = s.note_tags(found))?;
    let auto = app.settings().auto_update.unwrap_or(true);
    let released: Vec<Released> = fresh.into_iter().map(|(id, tag)| Released { name: app.port(&id).map(|p| p.name).unwrap_or_else(|_| id.clone()), id, tag }).collect();
    // The banner covers a launcher in front; a Windows notice only when it is behind or minimized.
    let behind = handle.get_webview_window("main").and_then(|w| w.is_focused().ok()) != Some(true);
    if behind {
        use tauri_plugin_notification::NotificationExt;
        // A port instalado com atualização automática já ganha o aviso da própria atualização.
        for r in released.iter().filter(|r| !(auto && app.port(&r.id).is_ok_and(|p| app.port_installed(&p)))) {
            let shown = handle.notification().builder().title(tr!("{name} {tag} saiu", name = r.name, tag = r.tag)).body(tr!("Abra o ImagicTheLauncher para ver.")).show();
            log_line("launcher.log", &format!("aviso do Windows de {} {}: {}", r.id, r.tag, shown.map_or_else(|e| e.to_string(), |_| "mostrado".into())));
        }
    }
    Ok(released)
}

#[tauri::command(async)]
fn unpin(app: State<App>, id: String) -> Res<()> {
    app.update(|s| {
        s.pinned.remove(&id);
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NewsView {
    news: news::News,
    stale: bool,
    read: Vec<String>,
    portwatch: Vec<tracker::Story>,
    portwatch_error: Option<String>,
}

#[tauri::command]
async fn news_load(app: State<'_, App>, force: bool) -> Res<NewsView> {
    let mut stale = false;
    let mut feed = None;
    if let Some(url) = config::data_url("news.json") {
        let signed = cache::fetch_signed(&app.http, &app.cache_dir, &url, 30 * 60, force, news::revision(config::EMBEDDED_NEWS.as_bytes()), |b| news::parse(b).is_some()).await;
        if signed.refused {
            log_line("launcher.log", "news.json publicado sem assinatura válida: ficou a cópia guardada ou a embutida");
        }
        if let Some(got) = signed.got {
            stale = got.stale;
            feed = news::parse(&got.body);
        }
    }
    let mut news = feed.or_else(|| news::parse(config::EMBEDDED_NEWS.as_bytes())).unwrap_or_default();
    news.localize(i18n::now());
    let (portwatch, portwatch_error) = match app.tracker().await {
        Ok((t, _)) => (t.news, None),
        Err(e) => (vec![], Some(e)),
    };
    Ok(NewsView { news, stale, read: app.settings().read_news, portwatch, portwatch_error })
}

#[tauri::command(async)]
fn news_read(app: State<App>, ids: Vec<String>) -> Res<()> {
    app.update(|s| {
        for id in ids {
            if !s.read_news.contains(&id) {
                s.read_news.push(id);
            }
        }
    })
}

#[tauri::command]
fn changelog() -> Vec<news::Section> {
    news::changelog_in(i18n::now())
}

#[tauri::command(async)]
fn mark_seen(app: State<App>) -> Res<()> {
    app.update(|s| s.last_seen_version = Some(config::VERSION.into()))
}

const UPDATE_CHECK_TIMEOUT: Duration = Duration::from_secs(15);
const UPDATE_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

#[tauri::command]
async fn update_check(handle: AppHandle) -> Res<Option<String>> {
    use tauri_plugin_updater::UpdaterExt;
    let Some(url) = config::updater_url() else { return Ok(None) };
    let checked = async {
        let updater = handle
            .updater_builder()
            .endpoints(vec![url.parse().map_err(|_| tr!("URL inválida."))?])
            .map_err(|e| e.to_string())?
            .header("User-Agent", config::user_agent())
            .map_err(|e| e.to_string())?
            .timeout(UPDATE_CHECK_TIMEOUT)
            .build()
            .map_err(|e| e.to_string())?;
        updater.check().await.map(|u| u.map(|u| u.version)).map_err(|e| e.to_string())
    }
    .await;
    // "No new version" and "could not check" are different answers: the failure is logged and told.
    if let Err(e) = &checked {
        log_line("launcher.log", &format!("busca de atualização falhou: {e}"));
    }
    checked
}

fn log_line(file: &str, line: &str) {
    use std::io::Write;
    let dir = config::data_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(file)) {
        let _ = writeln!(f, "{} {line}", config::now());
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StorageView {
    portable: bool,
    dir: String,
    warning: Option<String>,
    releases: String,
}

#[tauri::command]
fn storage_info() -> StorageView {
    let s = config::storage();
    StorageView { portable: s.portable, dir: s.data.display().to_string(), warning: s.warning(), releases: config::releases_url() }
}

#[tauri::command(async)]
fn data_open() -> Res<()> {
    let dir = config::data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| tr!("Não foi possível criar a pasta: {error}", error = e))?;
    tauri_plugin_opener::open_path(dir, None::<&str>).map_err(|e| tr!("Não foi possível abrir a pasta: {error}", error = e))
}

/// The portable zip has no installer to bring WebView2: without it, say so instead of closing mute.
#[cfg(windows)]
fn require_webview2() {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    if tauri::webview_version().is_ok() {
        return;
    }
    // Before the settings are read: the language of Windows.
    i18n::set(i18n::system());
    let text = windows::core::HSTRING::from(tr!("Falta o WebView2 da Microsoft neste PC. Instale pelo endereço abaixo e abra o launcher de novo.\n\nhttps://developer.microsoft.com/microsoft-edge/webview2/"));
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("ImagicTheLauncher"), MB_OK | MB_ICONERROR) };
    std::process::exit(1);
}

#[tauri::command]
async fn update_install(handle: AppHandle, app: State<'_, App>) -> Res<()> {
    use tauri_plugin_updater::UpdaterExt;
    // The installer would turn this copy into an installed one.
    if config::storage().portable {
        return Err(tr!("A versão portátil não se atualiza sozinha. Baixe a nova versão na página do launcher."));
    }
    // The installer ends this process: never in the middle of an install, a restore or a game.
    let _guard = app.claim(tr!("a atualização do launcher"), &tr!("Feche o jogo antes de atualizar o launcher."))?;
    let url = config::updater_url().ok_or_else(|| tr!("Canal de atualização não configurado."))?.parse().map_err(|_| tr!("URL inválida."))?;
    let updater = handle
        .updater_builder()
        .endpoints(vec![url])
        .map_err(|e| e.to_string())?
        .header("User-Agent", config::user_agent())
        .map_err(|e| e.to_string())?
        .timeout(UPDATE_CHECK_TIMEOUT)
        .build()
        .map_err(|e| e.to_string())?;
    let mut update = updater.check().await.map_err(|e| e.to_string())?.ok_or_else(|| tr!("Nenhuma versão nova."))?;
    update.timeout = Some(UPDATE_DOWNLOAD_TIMEOUT);
    let (mut done, mut last) = (0u64, std::time::Instant::now());
    let progress = |chunk: usize, total: Option<u64>| {
        done += chunk as u64;
        if last.elapsed() >= Duration::from_millis(100) || total == Some(done) {
            last = std::time::Instant::now();
            let _ = handle.emit("update-progress", Progress { id: "launcher".into(), phase: "baixando", done, total });
        }
    };
    let _ = std::fs::write(after_update_mark(), b"");
    if let Err(e) = update.download_and_install(progress, || {}).await {
        let _ = std::fs::remove_file(after_update_mark());
        return Err(e.to_string());
    }
    handle.restart()
}

pub fn run() {
    let data = config::data_dir();
    let cache_dir = data.join("cache");
    let settings_path = data.join("settings.json");
    install::clean_old_parts(&install::downloads_dir(), Duration::from_secs(7 * 86400));
    let embedded = Manifest::embedded();
    let manifest = match config::data_url("manifest.json").and_then(|u| cache::read_signed(&cache_dir, &u, embedded.revision)).and_then(|e| Manifest::parse(&e.body)) {
        Some(m) => match m.over(embedded) {
            (m, true) => (m, "cache"),
            (m, false) => (m, "embutido"),
        },
        None => (embedded, "embutido"),
    };
    let state = App {
        settings: Mutex::new(Settings::load(&settings_path)),
        settings_path,
        http: cache::client(Duration::from_secs(20), true),
        gh: github::GitHub::new(config::GITHUB_API, config::GITHUB_WEB, data.join("github-cache")),
        cache_dir,
        manifest: Mutex::new(manifest),
        child: Mutex::new(None),
        last_exit: Mutex::new(None),
        last_session: Mutex::new(None),
        busy: Mutex::new(None),
        cancel: tokio::sync::Notify::new(),
        sixm: Mutex::new(None),
        system: system::detect(),
        shaders: Default::default(),
        discord: Default::default(),
        play: Mutex::new(shortcut::play_arg(&std::env::args().collect::<Vec<_>>()).filter(|_| std::fs::remove_file(after_update_mark()).is_err())),
        picked_mod: Default::default(),
    };
    let _ = std::fs::remove_file(after_update_mark());
    let mut context = tauri::generate_context!();
    let webview = config::storage().webview();
    if webview.is_some() {
        #[cfg(windows)]
        require_webview2();
        // The window is built below, with WebView2's data beside the exe.
        context.config_mut().app.windows.iter_mut().for_each(|w| w.create = false);
    }
    use_language(&state.settings());
    tauri::Builder::default()
        // First: a second launcher hands its request to this window and exits.
        .plugin(tauri_plugin_single_instance::init(|handle, args, _| {
            // The installed and the portable copy never run together over the same game folder.
            let here = std::env::current_exe().map(|p| p.to_string_lossy().to_lowercase()).unwrap_or_default();
            if args.first().is_some_and(|a| Path::new(a).is_absolute() && a.to_lowercase() != here) {
                let _ = handle.emit("other-copy", ());
            }
            if let Some(id) = shortcut::play_arg(&args) {
                *handle.state::<App>().play.lock().unwrap() = Some(id);
                let _ = handle.emit("play-request", ());
            }
            if let Some(window) = handle.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .manage(state)
        .setup(move |app| {
            if let Some(dir) = &webview {
                for window in app.config().app.windows.clone() {
                    tauri::WebviewWindowBuilder::from_config(app.handle(), &window)?.data_directory(dir.clone()).build()?;
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            boot,
            catalog,
            manifest_load,
            port_view,
            port_versions,
            port_install,
            install_cancel,
            port_rollback,
            port_uninstall,
            runtimes_install,
            mods_load,
            mod_install,
            mod_remove,
            mod_toggle,
            mod_preview,
            port_mods,
            port_file_toggle,
            profile_save,
            profile_rename,
            profile_delete,
            profile_apply,
            saves_label,
            session_last,
            port_command,
            set_option,
            pc_check,
            play_pending,
            play_take,
            shortcut_info,
            shortcut_create,
            crash_changes,
            modfile_pick,
            modfile_preview,
            modfile_install,
            recommend,
            wizard_done,
            sessions_view,
            lab_stats,
            lab_estimates,
            lab_builds,
            lab_mods,
            servers_load,
            port_card,
            port_outside,
            sixm_view,
            sixm_open,
            sixm_port_view,
            sixm_port_install,
            sixm_port_remove,
            port_launch,
            port_stop,
            port_exit,
            port_log,
            logs_pack,
            keys_view,
            keys_change,
            saves_progress,
            saves_view,
            saves_backup,
            saves_restore,
            saves_import,
            saves_export,
            transfer::saves_sources,
            transfer::saves_transfer,
            space::disk_usage,
            space::downloads_clear,
            space::previous_clear,
            adopt::adopt_pick,
            adopt::adopt_confirm,
            notes_seen,
            shaders::shaders_view,
            shaders::shaders_prepare,
            shaders::shaders_stop,
            shaders::shaders_clear,
            set_backup_keep,
            playing,
            game_detect,
            game_choose,
            game_check,
            set_vendor,
            set_discord,
            set_language,
            select_port,
            unpin,
            set_auto_update,
            set_follow,
            follow_check,
            news_load,
            news_read,
            changelog,
            mark_seen,
            update_check,
            update_install,
            storage_info,
            data_open,
            set_gamepad
        ])
        .run(context)
        .expect("error while running ImagicTheLauncher");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_app(dir: &Path) -> App {
        App {
            settings: Mutex::new(Settings::default()),
            settings_path: dir.join("settings.json"),
            cache_dir: dir.join("cache"),
            http: cache::client(Duration::from_secs(1), true),
            gh: github::GitHub::new("http://127.0.0.1:9", "http://127.0.0.1:9", dir.join("gh")),
            manifest: Mutex::new((Manifest::default(), "embutido")),
            child: Mutex::new(None),
            last_exit: Mutex::new(None),
            last_session: Mutex::new(None),
            busy: Mutex::new(None),
            cancel: tokio::sync::Notify::new(),
            sixm: Mutex::new(None),
            system: Default::default(),
            shaders: Default::default(),
            discord: Default::default(),
            play: Default::default(),
            picked_mod: Default::default(),
        }
    }

    #[test]
    fn one_action_at_a_time_and_none_while_playing() {
        let dir = tempfile::tempdir().unwrap();
        let app = test_app(dir.path());
        let launching = app.claim("a abertura do VODKA".into(), "").unwrap();
        let install = app.claim("a instalação do VODKA".into(), "Feche o jogo.").err().unwrap();
        assert_eq!(install, "Espere terminar: a abertura do VODKA.", "install refused while Jogar backs up the saves");
        assert!(app.claim("a atualização do launcher".into(), "x").is_err(), "launcher update refused too");
        drop(launching);
        assert!(app.claim("a instalação do VODKA".into(), "x").is_ok(), "freed when the action ends");
        assert!(app.busy.lock().unwrap().is_none());
        let child = std::process::Command::new("cmd").args(["/c", "ping -n 30 127.0.0.1 >nul"]).spawn().unwrap();
        *app.child.lock().unwrap() =
            Some(Running { id: "vodka".into(), child, job: None, code: None, stopped: false, tag: "v1".into(), started: 0, parked: None, setup: Default::default(), ram_peak: 0 });
        assert_eq!(app.claim("a instalação do VODKA".into(), "Feche o jogo.").err().unwrap(), "Feche o jogo.");
        assert_eq!(app.claim("a abertura do VODKA".into(), "").err().unwrap(), "O vodka já está aberto.");
        assert!(app.busy.lock().unwrap().is_none(), "a refused claim takes nothing");
        let _ = app.child.lock().unwrap().as_mut().unwrap().child.kill();
    }

    #[cfg(windows)]
    #[test]
    fn a_second_6m_is_refused_while_the_first_runs() {
        let dir = tempfile::tempdir().unwrap();
        let app = test_app(dir.path());
        let mut child = std::process::Command::new("cmd").args(["/c", "ping -n 30 127.0.0.1 >nul"]).spawn().unwrap();
        let job = launch::Job::new().filter(|j| j.assign(&child)).unwrap();
        *app.sixm.lock().unwrap() = Some(job);
        assert_eq!(app.open_sixm().unwrap_err(), "O 6M já está aberto. Feche-o antes de abrir de novo.");
        assert!(app.busy.lock().unwrap().is_none(), "the refusal takes nothing");
        assert!(app.sixm.lock().unwrap().as_ref().unwrap().terminate());
        child.wait().unwrap();
        let start = std::time::Instant::now();
        while app.sixm.lock().unwrap().as_ref().unwrap().active() > 0 && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(app.open_sixm().unwrap_err(), "Instale o 6M primeiro.", "closed: it may open again");
    }

    #[test]
    fn a_port_that_loads_only_dlls_never_gets_an_asi() {
        let m = Manifest::embedded();
        let yotikz = m.port("yotikz").unwrap();
        let err = App::mod_fits(yotikz, "ViceNativeELS.asi").unwrap_err();
        assert_eq!(err, "O Yotikz só carrega .dll da pasta de mods; este mod é .asi.");
        assert!(App::mod_fits(yotikz, "Achievements.dll").is_ok());
        assert!(App::mod_fits(m.port("vodka").unwrap(), "worldsmith.asi").is_ok(), "no list: any mod");
        assert_eq!(App::fitting_mods(yotikz, &m.mods), ["gta-vi-achievements"], "the catalog offers Yotikz only the .dll");
        assert_eq!(App::fitting_mods(m.port("vodka").unwrap(), &m.mods).len(), m.mods.len());
    }

    #[test]
    fn live_log_reads_new_bytes_and_restarts_after_truncate() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("p.log");
        assert_eq!(read_from(&log, 0, 10), (String::new(), 0));
        std::fs::write(&log, "0123456789abc").unwrap();
        assert_eq!(read_from(&log, u64::MAX, 4), ("9abc".into(), 13), "first read is the tail");
        std::fs::write(&log, "0123456789abcdef").unwrap();
        assert_eq!(read_from(&log, 13, 100), ("def".into(), 16));
        std::fs::write(&log, "new").unwrap();
        assert_eq!(read_from(&log, 16, 100), ("new".into(), 3), "a new session starts over");
    }
}
