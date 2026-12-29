//! "Preparar shaders": runs the port's documented preparation hidden, follows it, remembers with which
//! version, card and driver it ran, and clears the shader cache of the ports that document it as safe.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};

use crate::manifest::{safe_exe, safe_launch_value, OptionKind, Port};
use crate::{config, game, install, launch, saves, sixm_port, space, system, App, Res};

/// How the port tells where the preparation is.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    #[default]
    None,
    /// Lines `PROGRESS <done>/<total>`.
    Progress,
    /// Lines `@progress <step> <done> <total> <seconds left>`.
    AtProgress,
    /// A file of `name<TAB>value` lines with `made` and `total`.
    File,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Prepare {
    /// The engine, inside the port folder; it may not be the exe "Jogar" opens.
    pub exe: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// On top of the port's own launch variables.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub progress: Kind,
    /// Where `Kind::File` is written, in the order the port looks (same templates as the saves).
    #[serde(default)]
    pub file: Vec<String>,
    /// How long the author says it takes; empty when not documented.
    #[serde(default)]
    pub duration: String,
}

const LOCAL: &str = "{localAppData}";

impl Prepare {
    pub fn valid(&self, id: &str, prefixes: &[String]) -> bool {
        // The one variable without the port's prefix: it asks the engine to write progress lines.
        let launcher_flag = format!("{}_LAUNCHER", id.to_ascii_uppercase());
        let own = |k: &str| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && (k == launcher_flag || prefixes.iter().any(|p| !p.is_empty() && k.starts_with(p.as_str())));
        let value = |v: &str| match v.strip_prefix(LOCAL) {
            Some(rest) => safe_launch_value(&format!("{{dataDir}}{rest}")),
            None => safe_launch_value(v),
        };
        safe_exe(&self.exe)
            && self.args.len() <= 20
            && self.args.iter().all(|a| safe_launch_value(a))
            && self.env.iter().all(|(k, v)| own(k) && value(v))
            && (self.progress == Kind::File) != self.file.is_empty()
            && self.file.iter().all(|t| saves::valid_template(t, prefixes))
            && self.duration.chars().count() <= 200
    }
}

/// A shader cache folder we accept to clear: its name is `cache`, inside the port or an app's own folder.
pub fn valid_cache(t: &str, prefixes: &[String]) -> bool {
    (t.starts_with("{portDir}") || t.starts_with("%LOCALAPPDATA%")) && saves::valid_template(t, prefixes) && t.rsplit(['\\', '/']).next() == Some("cache")
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    /// "shaders" or "pipelines", when the port says which step it is on.
    pub step: Option<String>,
    pub seconds_left: Option<u64>,
}

/// The newest progress in `text` (the log, or the progress file).
pub fn progress(kind: Kind, text: &str) -> Option<Progress> {
    let number = |s: &str| s.trim().parse::<u64>().ok();
    let found = match kind {
        Kind::None => None,
        Kind::Progress => text.lines().rev().find_map(|l| {
            let (done, total) = l.split_once("PROGRESS ")?.1.split_whitespace().next()?.split_once('/')?;
            Some(Progress { done: number(done)?, total: number(total)?, ..Default::default() })
        }),
        Kind::AtProgress => text.lines().rev().find_map(|l| {
            let mut w = l.split_once("@progress ")?.1.split_whitespace();
            let step = w.next().filter(|s| ["shaders", "pipelines"].contains(s))?;
            let (done, total) = (number(w.next()?)?, number(w.next()?)?);
            Some(Progress { done, total, step: Some(step.into()), seconds_left: w.next().and_then(number) })
        }),
        Kind::File => {
            let field = |name: &str| text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix('\t').and_then(number));
            field("made").zip(field("total")).map(|(done, total)| Progress { done, total, ..Default::default() })
        }
    };
    found.filter(|p| p.total > 0 && p.done <= p.total)
}

/// The launch plan of the preparation: the engine, with the port's own variables plus the ones the
/// preparation needs. Options "Jogar" would pass go along, so the same shaders are prepared.
pub fn plan(
    port: &Port,
    game_dir: &Path,
    data_dir: &Path,
    all_prefixes: &[String],
    chosen: &BTreeMap<String, String>,
    env: impl Fn(&str) -> Option<String>,
) -> Result<launch::Plan, String> {
    let prepare = port.prepare.as_ref().ok_or_else(|| tr!("Este port não tem preparo de shaders."))?;
    let port_dir = game_dir.join(&port.subdir);
    let mut port = port.clone();
    for (k, v) in &prepare.env {
        let mut v = v.clone();
        if let Some(rest) = v.strip_prefix(LOCAL) {
            v = format!("{}{rest}", env("LOCALAPPDATA").ok_or_else(|| tr!("O Windows não informou a pasta LOCALAPPDATA."))?);
        }
        port.launch.env.insert(k.clone(), v);
    }
    // `launch::plan` leaves out a `{portDir}` folder that is not there. The cache is made now, so this
    // run and every "Jogar" after it use the same one. Never the data folder: one that appears empty
    // would hide the saves the port keeps elsewhere.
    for (_, v) in port.launch.env.iter().filter(|(k, _)| k.ends_with("_CACHE_DIR")) {
        if let Some(rest) = v.strip_prefix("{portDir}") {
            std::fs::create_dir_all(port_dir.join(rest.trim_start_matches(['\\', '/']).replace('/', "\\"))).map_err(|e| install::io_message(&e))?;
        }
    }
    port.launch.args = prepare.args.clone();
    // Command line options belong to the game command, not to a `prepare-shaders` subcommand.
    if !prepare.args.first().is_some_and(|a| a == "run" || a == "play") {
        port.options.retain(|o| o.kind == OptionKind::Env);
    }
    let exe = format!("{}/{}", port.subdir, prepare.exe);
    launch::plan(&port, game_dir, &exe, data_dir, all_prefixes, std::env::vars().map(|(k, _)| k), chosen).ok_or_else(|| tr!("A pasta do jogo não tem o game_scarlett_master.exe."))
}

#[derive(Debug, PartialEq)]
pub struct Ended {
    pub code: i32,
    pub stopped: bool,
}

/// Runs the plan in its own job until everything it opened has ended, or `stop` is set.
pub fn run(plan: &launch::Plan, log: &Path, stop: &AtomicBool, every: Duration, mut tick: impl FnMut()) -> Result<Ended, String> {
    let (mut child, job) = launch::spawn(plan, log)?;
    if let Some(job) = &job {
        // Hidden work must not outlive the launcher.
        job.kill_on_close();
    }
    let mut code = None;
    let mut stopped = false;
    loop {
        if code.is_none() {
            code = child.try_wait().map_err(|e| install::io_message(&e))?.map(|s| s.code().unwrap_or(-1));
        }
        if let Some(code) = code.filter(|_| job.as_ref().is_none_or(|j| j.active() == 0)) {
            return Ok(Ended { code, stopped });
        }
        if stop.load(Ordering::Relaxed) && !stopped {
            stopped = true;
            if !job.as_ref().is_some_and(|j| j.terminate()) {
                child.kill().map_err(|e| install::io_message(&e))?;
            }
        }
        tick();
        std::thread::sleep(every);
    }
}

/// With which version, card and driver the shaders were last prepared.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub tag: String,
    pub gpu: Option<String>,
    pub driver: Option<[u16; 4]>,
    pub at: u64,
}

impl Record {
    /// Something that makes the ports redo shaders changed; unknown card or driver is not a change.
    pub fn stale(&self, tag: &str, gpu: Option<&str>, driver: Option<[u16; 4]>) -> bool {
        self.tag != tag || matches!((&self.gpu, gpu), (Some(a), Some(b)) if a != b) || matches!((self.driver, driver), (Some(a), Some(b)) if a != b)
    }
}

fn records_path() -> PathBuf {
    config::data_dir().join("shaders.json")
}

fn records() -> BTreeMap<String, Record> {
    std::fs::read(records_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn remember(id: &str, record: Option<Record>) -> Result<(), String> {
    let mut all = records();
    match record {
        Some(r) => all.insert(id.into(), r),
        None => all.remove(id),
    };
    let body = serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?;
    crate::cache::atomic_write(&records_path(), &body).map_err(|e| e.to_string())
}

/// Removes a shader cache folder: never through a link, never one holding saves; renamed first, so a
/// file in use refuses the whole thing instead of leaving half a cache. An empty folder stays.
pub fn clear(cache: &Path, base: &Path, saves: &[PathBuf]) -> Result<(), String> {
    let refuse = |why: &str| Err(tr!("Cache não apagado: {why}", why = crate::i18n::text(why)));
    let Ok(below) = cache.strip_prefix(base) else { return refuse(/* t */ "a pasta não está onde deveria.") };
    let mut walked = base.to_path_buf();
    for part in below.components() {
        walked.push(part);
        if !std::fs::symlink_metadata(&walked).is_ok_and(|m| m.is_dir() && !install::is_link(&m)) {
            return refuse(/* t */ "a pasta não existe ou é um atalho para outro lugar.");
        }
    }
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    if below.as_os_str().is_empty() || cache.join("data").exists() || saves.iter().any(|s| lower(s).starts_with(lower(cache))) {
        return refuse(/* t */ "há saves dentro dessa pasta.");
    }
    let trash = PathBuf::from(format!("{}.imagic-apagando", cache.display()));
    install::discard(cache, &trash)?;
    std::fs::create_dir_all(cache).map_err(|e| install::io_message(&e))
}

#[derive(Default)]
pub struct Active {
    stop: AtomicBool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cache {
    path: String,
    size: u64,
    /// Installed ports that use the same folder.
    shared: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Last {
    at: u64,
    stale: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    can_prepare: bool,
    duration: String,
    /// It only redoes what earlier play sessions wrote down.
    from_sessions: bool,
    last: Option<Last>,
    cache: Option<Cache>,
}

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok()
}

fn cache_dir(port: &Port, port_dir: &Path) -> Option<PathBuf> {
    saves::resolve(std::slice::from_ref(port.shader_cache.as_ref()?), port_dir, env)
}

fn card() -> (Option<String>, Option<[u16; 4]>) {
    let facts = system::facts();
    (facts.gpu, facts.driver)
}

#[tauri::command(async)]
pub fn shaders_view(app: State<App>, id: String) -> Res<View> {
    let port = app.port(&id)?;
    let port_dir = app.game_dir()?.join(&port.subdir);
    let install = app.settings().install(&id).cloned().ok_or_else(|| tr!("Instale o port primeiro."))?;
    let dir = cache_dir(&port, &port_dir);
    // A record whose cache went away with the port folder says nothing anymore.
    let gone = port.shader_cache.as_ref().is_some_and(|t| t.starts_with("{portDir}")) && dir.as_ref().is_some_and(|d| !d.is_dir());
    let last = records().remove(&id).filter(|_| !gone).map(|r| {
        let (gpu, driver) = card();
        Last { at: r.at, stale: r.stale(&install.tag, gpu.as_deref(), driver) }
    });
    let cache = dir.filter(|d| d.is_dir()).and_then(|d| {
        let size = space::size(&d);
        let shared = app
            .manifest()
            .ports
            .iter()
            .filter(|p| p.id != id && port.shader_cache.as_ref().is_some_and(|t| !t.starts_with("{portDir}") && p.shader_cache.as_ref() == Some(t)) && app.port_installed(p))
            .map(|p| p.name.clone())
            .collect();
        (size > 0).then(|| Cache { path: d.to_string_lossy().into_owned(), size, shared })
    });
    let prepare = port.prepare.as_ref();
    Ok(View {
        can_prepare: prepare.is_some(),
        duration: prepare.map(|p| p.duration.clone()).unwrap_or_default(),
        from_sessions: prepare.is_some_and(|p| p.env.iter().any(|(k, v)| k.ends_with("_PRELOAD") && v == "1")),
        last,
        cache,
    })
}

#[derive(Serialize, Clone)]
struct Tick {
    id: String,
    progress: Option<Progress>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Outcome {
    Done,
    Stopped,
    Failed { message: String },
}

#[tauri::command]
pub async fn shaders_prepare(handle: AppHandle, app: State<'_, App>, id: String) -> Res<Outcome> {
    let port = app.port(&id)?;
    let game_dir = app.game_dir()?;
    let _guard = app.claim(tr!("a preparação de shaders do {name}", name = port.name), &tr!("Feche o jogo antes de preparar os shaders."))?;
    let blocking: Vec<String> = game::check(&game_dir).into_iter().filter(|i| i.blocking).map(|i| i.text).collect();
    if !blocking.is_empty() {
        return Err(blocking.join(" "));
    }
    let install = app.settings().install(&id).cloned().ok_or_else(|| tr!("Instale o port primeiro."))?;
    let data = config::data_dir().join("ports").join(&id);
    let chosen = app.settings().options.get(&id).cloned().unwrap_or_default();
    let plan = plan(&port, &game_dir, &data, &app.manifest().env_prefixes(), &chosen, env)?;
    let port_dir = game_dir.join(&port.subdir);
    if sixm_port::running(&game_dir.join(&install.exe)) || sixm_port::running(&plan.exe) {
        return Err(tr!("O {name} está aberto. Feche-o antes de preparar os shaders.", name = port.name));
    }
    let (exe, sha) = (game_dir.join(&install.exe), install.exe_sha256.clone());
    app.shaders.stop.store(false, Ordering::Relaxed);
    let stop_app = handle.clone();
    let tag = install.tag.clone();
    tokio::task::spawn_blocking(move || {
        use tauri::Manager;
        if let Some(changed) = launch::exe_changed(&exe, sha.as_deref()).or_else(|| launch::files_changed(&port_dir)) {
            return Err(changed);
        }
        let app = stop_app.state::<App>();
        let log = config::data_dir().join("logs").join(format!("{id}-shaders.log"));
        let prepare = port.prepare.clone().unwrap_or_default();
        let file = saves::resolve(&prepare.file, &port_dir, env);
        let start = std::time::SystemTime::now();
        let ended = run(&plan, &log, &app.shaders.stop, Duration::from_millis(500), || {
            let text = match prepare.progress {
                Kind::None => String::new(),
                // A file left by an earlier run says nothing about this one.
                Kind::File => file.as_deref().filter(|f| std::fs::metadata(f).and_then(|m| m.modified()).is_ok_and(|m| m >= start)).map(|f| crate::read_from(f, u64::MAX, 4 << 10).0).unwrap_or_default(),
                _ => crate::read_from(&log, u64::MAX, 64 << 10).0,
            };
            let _ = handle.emit("shader-progress", Tick { id: id.clone(), progress: progress(prepare.progress, &text) });
        })?;
        Ok(match ended {
            Ended { stopped: true, .. } => Outcome::Stopped,
            Ended { code: 0, .. } => {
                let (gpu, driver) = card();
                remember(&id, Some(Record { tag, gpu, driver, at: config::now() }))?;
                Outcome::Done
            }
            Ended { code, .. } => {
                let tail = crate::read_from(&log, u64::MAX, 64 << 10).0;
                let advice = crate::crash::explain(Some(code), &tail).map(|a| format!(" {} {}", a.problem, a.action)).unwrap_or_default();
                Outcome::Failed { message: tr!("O port parou com erro (código {code}).{advice}", code = crate::crash::code_text(code), advice = advice) }
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn shaders_stop(app: State<App>) {
    app.shaders.stop.store(true, Ordering::Relaxed);
}

#[tauri::command(async)]
pub fn shaders_clear(app: State<App>, id: String) -> Res<()> {
    let port = app.port(&id)?;
    let game_dir = app.game_dir()?;
    let _guard = app.claim(tr!("a limpeza do cache de shaders do {name}", name = port.name), &tr!("Feche o jogo antes de limpar o cache de shaders."))?;
    let port_dir = game_dir.join(&port.subdir);
    let template = port.shader_cache.as_ref().ok_or_else(|| tr!("Este port não documenta como limpar o cache."))?;
    let cache = cache_dir(&port, &port_dir).ok_or_else(|| tr!("Não achamos a pasta do cache."))?;
    let base = if template.starts_with("{portDir}") { port_dir.clone() } else { PathBuf::from(env("LOCALAPPDATA").ok_or_else(|| tr!("Não achamos a pasta do cache."))?) };
    let saves: Vec<PathBuf> = port.saves.iter().filter_map(|t| saves::resolve(std::slice::from_ref(t), &port_dir, env)).collect();
    clear(&cache, &base, &saves)?;
    // Every port that reads this folder has to prepare again, not only this one.
    for p in app.manifest().ports.iter().filter(|p| cache_dir(p, &game_dir.join(&p.subdir)).is_some_and(|c| c == cache)) {
        remember(&p.id, None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;

    fn manifest(prepare: &str) -> Manifest {
        let raw = format!(
            r#"{{"version":1,"ports":[{{"id":"mandy","name":"M","repo":"a/m","variants":{{"any":{{"asset":"m.zip"}}}},
            "launch":{{"envPrefixes":["LEONIDA_"]}},"shaderCache":"%LOCALAPPDATA%\\leonida\\cache","prepare":{prepare}}}]}}"#
        );
        Manifest::parse(raw.as_bytes()).unwrap()
    }

    #[test]
    fn a_bad_prepare_entry_only_drops_the_field() {
        let good = r#"{"exe":"leonida.exe","args":["first-start","{gameExe}"],"env":{"MANDY_LAUNCHER":"1","LEONIDA_CACHE_DIR":"{localAppData}\\x\\cache"},"progress":"atProgress","duration":"30 min"}"#;
        let m = manifest(good);
        assert!(m.port("mandy").unwrap().prepare.is_some());
        assert!(m.port("mandy").unwrap().shader_cache.is_some());
        for bad in [
            r#"{"exe":"..\\x.exe"}"#,
            r#"{"exe":"C:\\x.exe"}"#,
            r#"{"exe":"a.exe","args":["..\\x"]}"#,
            r#"{"exe":"a.exe","env":{"PATH":"x"}}"#,
            r#"{"exe":"a.exe","env":{"LEONIDA_X":"C:\\x"}}"#,
            r#"{"exe":"a.exe","env":{"LEONIDA_X":"{localAppData}\\..\\x"}}"#,
            r#"{"exe":"a.exe","progress":"telepathy"}"#,
            r#"{"exe":"a.exe","progress":"file"}"#,
            r#"{"exe":"a.exe","progress":"file","file":["%APPDATA%\\a\\b"]}"#,
            "7",
        ] {
            let m = manifest(bad);
            assert!(m.port("mandy").expect("the port stays").prepare.is_none(), "{bad}");
        }
        let p = ["LARP_".to_string()];
        assert!(valid_cache("{portDir}\\cache", &p) && valid_cache("%LOCALAPPDATA%\\larp\\cache", &p));
        for bad in ["%LOCALAPPDATA%\\larp\\data", "%LOCALAPPDATA%\\cache", "{portDir}", "{portDir}\\data", "C:\\cache", "%APPDATA%\\a\\cache", "{portDir}\\..\\cache"] {
            assert!(!valid_cache(bad, &p), "{bad}");
        }
    }

    #[test]
    fn reads_each_progress_format() {
        let p = |done, total, step: Option<&str>, seconds_left| Some(Progress { done, total, step: step.map(Into::into), seconds_left });
        assert_eq!(progress(Kind::Progress, "x\nPROGRESS 3/10\nPROGRESS 7/10\nnoise"), p(7, 10, None, None));
        assert_eq!(progress(Kind::AtProgress, "@progress shaders 500 2000 90\n@progress pipelines 25 100 60\r\n"), p(25, 100, Some("pipelines"), Some(60)));
        assert_eq!(progress(Kind::File, "made\t120\ntotal\t94000\nphase\tcompiling\ndone\t0\n"), p(120, 94000, None, None));
        for bad in ["", "PROGRESS a/b", "PROGRESS 11/10", "PROGRESS 0/0"] {
            assert_eq!(progress(Kind::Progress, bad), None, "{bad}");
        }
        assert_eq!(progress(Kind::None, "PROGRESS 1/2"), None);
    }

    #[test]
    fn plan_runs_the_engine_with_the_port_and_prepare_variables() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("game_scarlett_master.exe"), b"MZ").unwrap();
        let m = manifest(r#"{"exe":"leonida.exe","args":["first-start","{gameExe}"],"env":{"MANDY_LAUNCHER":"1","LEONIDA_CACHE_DIR":"{portDir}\\cache","LEONIDA_DATA_DIR":"{portDir}\\data","LEONIDA_X":"{localAppData}\\a\\cache"}}"#);
        let plan = plan(m.port("mandy").unwrap(), root.path(), &root.path().join("d"), &m.env_prefixes(), &Default::default(), |_| Some("X:\\Local".into())).unwrap();
        assert_eq!(plan.exe, root.path().join("mandy\\leonida.exe"));
        assert_eq!(plan.args[0], "first-start");
        let set: BTreeMap<_, _> = plan.set.into_iter().collect();
        assert_eq!(set["MANDY_LAUNCHER"], "1");
        assert_eq!(set["LEONIDA_X"], "X:\\Local\\a\\cache");
        assert!(root.path().join("mandy").join("cache").is_dir() && set.contains_key("LEONIDA_CACHE_DIR"));
        assert!(!root.path().join("mandy").join("data").exists() && !set.contains_key("LEONIDA_DATA_DIR"), "a data folder never appears out of nowhere");
    }

    #[cfg(windows)]
    #[test]
    fn runs_until_the_end_or_until_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let cmd = PathBuf::from(std::env::var("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32").join("cmd.exe");
        let plan = |line: &str| launch::Plan { exe: cmd.clone(), cwd: dir.path().into(), args: vec!["/c".into(), line.into()], set: vec![], remove: vec![], create: vec![] };
        let log = dir.path().join("p.log");
        let fast = Duration::from_millis(50);
        let stop = AtomicBool::new(false);
        assert_eq!(run(&plan("echo PROGRESS 1/1"), &log, &stop, fast, || {}).unwrap(), Ended { code: 0, stopped: false });
        assert!(std::fs::read_to_string(&log).unwrap().contains("PROGRESS 1/1"));
        assert_eq!(run(&plan("exit 3"), &log, &stop, fast, || {}).unwrap().code, 3);
        let started = std::time::Instant::now();
        let ended = run(&plan("ping -n 30 127.0.0.1 >nul"), &log, &stop, fast, || stop.store(true, Ordering::Relaxed)).unwrap();
        assert!(ended.stopped && started.elapsed() < Duration::from_secs(10), "stop takes the whole tree down");
    }

    #[test]
    fn a_new_version_card_or_driver_makes_it_stale() {
        let r = Record { tag: "v1".into(), gpu: Some("A".into()), driver: Some([1, 2, 3, 4]), at: 0 };
        assert!(!r.stale("v1", Some("A"), Some([1, 2, 3, 4])) && !r.stale("v1", None, None));
        assert!(r.stale("v2", Some("A"), Some([1, 2, 3, 4])) && r.stale("v1", Some("B"), None) && r.stale("v1", Some("A"), Some([1, 2, 3, 5])));
    }

    #[test]
    fn clearing_the_cache_never_touches_saves_or_follows_links() {
        let root = tempfile::tempdir().unwrap();
        let port = root.path().join("p");
        let cache = port.join("cache");
        std::fs::create_dir_all(cache.join("shaders")).unwrap();
        std::fs::write(cache.join("shaders").join("a.bin"), b"x").unwrap();
        std::fs::create_dir_all(port.join("data")).unwrap();
        std::fs::write(port.join("data").join("save"), b"keep").unwrap();
        clear(&cache, &port, &[port.join("data")]).unwrap();
        assert!(cache.is_dir() && std::fs::read_dir(&cache).unwrap().next().is_none(), "empty folder stays");
        assert!(port.join("data").join("save").is_file());
        std::fs::write(cache.join("a"), b"x").unwrap();
        assert!(clear(&cache, &port, &[cache.join("Saves")]).is_err(), "saves inside");
        assert!(clear(&port, &port, &[]).is_err(), "never the base itself");
        assert!(clear(&root.path().join("other"), &port, &[]).is_err(), "outside the base");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let link = port.join("linked");
            let made = std::process::Command::new("cmd").raw_arg(format!("/c mklink /J \"{}\" \"{}\"", link.display(), port.join("data").display())).creation_flags(0x0800_0000).output().unwrap();
            assert!(made.status.success());
            assert!(clear(&link, &port, &[]).is_err(), "a junction is not followed");
            assert!(port.join("data").join("save").is_file());
        }
        std::fs::create_dir_all(cache.join("data")).unwrap();
        assert!(clear(&cache, &port, &[]).is_err(), "a data folder inside");
    }
}
