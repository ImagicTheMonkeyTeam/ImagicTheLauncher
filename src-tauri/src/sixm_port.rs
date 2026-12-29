//! "Instalar 6M neste port": the official 6M program puts its two libraries in the mods folder the
//! port's engine reads. We only run it (hidden, with a time limit), read what it says, and remember
//! which libraries it put there so they can be taken out again.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::install::io_message;

const CLIENT: &str = "sixm.dll";
const HOST: &str = "sixm_host.dll";
/// In each folder where the install created a library: the names it created.
const MARK: &str = ".imagic-6m.json";
/// Engine names the 6M program knows.
const ENGINES: &[&str] = &["larp.exe", "vodka.exe", "minixs.exe", "darner.exe", "jaxe.exe", "victory.exe", "foxhound.exe"];
pub const CHECK_LIMIT: Duration = Duration::from_secs(60);
/// The install downloads the client and checks its signature.
pub const INSTALL_LIMIT: Duration = Duration::from_secs(300);

/// The port's engine, never its author's launcher. `direct`: our list starts `exe` with the game on
/// its command line, so it is the engine itself. Otherwise only one engine with a known name in the
/// port folder is certain enough.
pub fn engine(port_dir: &Path, exe: &Path, direct: bool) -> Option<PathBuf> {
    let known = |p: &Path| p.file_name().is_some_and(|n| ENGINES.iter().any(|e| n.eq_ignore_ascii_case(e)));
    if direct || known(exe) {
        return Some(exe.to_path_buf());
    }
    let mut roots = vec![port_dir.to_path_buf()];
    // A port kept inside a top folder of its own.
    roots.extend(exe.parent().filter(|p| *p != port_dir && p.starts_with(port_dir)).map(Path::to_path_buf));
    let mut found: Vec<PathBuf> = vec![];
    for root in roots {
        for sub in ["", "bin", "target/release"] {
            for name in ENGINES {
                let p = if sub.is_empty() { root.join(name) } else { root.join(sub).join(name) };
                if p.is_file() && !found.contains(&p) {
                    found.push(p);
                }
            }
        }
    }
    (found.len() == 1).then(|| found.remove(0))
}

/// An exe that is running cannot be opened for writing (nothing is written).
pub fn running(exe: &Path) -> bool {
    std::fs::OpenOptions::new().write(true).open(exe).is_err_and(|e| e.raw_os_error() == Some(32))
}

pub struct Output {
    pub ok: bool,
    pub out: String,
    pub err: String,
}

/// Runs the 6M program hidden, with no keyboard to wait on, and gives up after `limit`.
pub fn run(exe: &Path, args: &[OsString], limit: Duration) -> Result<Output, String> {
    let mut command = Command::new(exe);
    command.args(args).current_dir(exe.parent().unwrap_or(Path::new("."))).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // Left in the user's environment, these would send the files somewhere else.
    for var in ["LARP_EXE", "LARP_MODS", "LARP_MODS_DIR", "LARP_DATA_DIR", "LARP_CACHE_DIR", "LARP_GAME_DIR"] {
        command.env_remove(var);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|e| io_message(&e))?;
    let job = crate::launch::Job::new().filter(|j| j.assign(&child));
    fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(pipe) = pipe {
                let _ = pipe.take(1 << 20).read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    }
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let start = Instant::now();
    loop {
        match child.try_wait().map_err(|e| io_message(&e))? {
            Some(status) => return Ok(Output { ok: status.success(), out: out.join().unwrap_or_default(), err: err.join().unwrap_or_default() }),
            None if start.elapsed() > limit => {
                if let Some(job) = &job {
                    job.terminate();
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(tr!("O instalador do 6M não terminou em {seconds} segundos e foi fechado.", seconds = limit.as_secs()));
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Where the 6M program says it works, from what it prints.
pub struct Plan {
    pub family: String,
    pub mods: PathBuf,
    pub host: PathBuf,
}

fn line<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|l| l.strip_prefix(key)).map(str::trim)
}

/// As Windows compares names: any case, either slash.
fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

fn inside(path: &Path, dir: &Path) -> bool {
    let path = norm(path);
    path.starts_with(&format!("{}\\", norm(dir))) && !path.split('\\').any(|part| part == "..")
}

pub enum Checked {
    Ready(Plan),
    NoLoader,
    /// The program could not say; the reason, in Portuguese.
    Failed(String),
}

/// `--check`: changes nothing. The runner it names must be the very engine we passed: with a
/// program it does not know, it would pick another one in the folders around it.
pub fn check(output: &Output, engine: &Path) -> Checked {
    if !output.ok {
        return match output.err.contains("can't load mods") {
            true => Checked::NoLoader,
            false => Checked::Failed(explain(&output.err)),
        };
    }
    let plan = (|| {
        let (runner, family) = line(&output.out, "Runner: ")?.rsplit_once(" (")?;
        if norm(Path::new(runner)) != norm(engine) {
            return None;
        }
        let host = Path::new(line(&output.out, "Host: ")?).parent()?.to_path_buf();
        let mods = PathBuf::from(line(&output.out, "Mods: ")?);
        (mods.is_absolute() && host.is_absolute()).then(|| Plan { family: family.trim_end_matches(')').into(), mods, host })
    })();
    match plan {
        Some(p) => Checked::Ready(p),
        None => Checked::Failed(tr!("O instalador do 6M não reconheceu o motor deste port. Não vamos instalar às cegas.")),
    }
}

/// The program's own reason, with what it means in Portuguese.
pub fn explain(err: &str) -> String {
    let said = err.lines().rev().find(|l| !l.trim().is_empty()).map(str::to_string).unwrap_or_else(|| tr!("sem mensagem"));
    let said = said.trim();
    let said = said.strip_prefix("FasterMP Launcher: ").unwrap_or(said);
    let what = [
        ("isn't a runner FasterMP knows", /* t */ "O 6M não reconhece o motor deste port."),
        ("No runner", /* t */ "O 6M não reconhece o motor deste port."),
        ("game executable", /* t */ "O 6M não achou o executável do jogo."),
        ("Could not verify the FasterMP download", /* t */ "Não deu para baixar e conferir o 6M. Verifique sua internet. Nenhuma DLL mudou."),
        ("antivirus. Allow", /* t */ "O antivírus apagou o arquivo. Libere a pasta do port nele e tente de novo."),
        ("still has the old", /* t */ "Algo ainda usa o arquivo antigo. Feche o jogo e tente de novo."),
        ("Could not lock the mods folder", /* t */ "Outro instalador do 6M está usando a pasta. Feche-o e tente de novo."),
    ]
    .iter()
    .find(|(mark, _)| said.contains(mark))
    .map_or(/* t */ "O instalador do 6M parou com erro.", |(_, text)| text);
    tr!("{what} Mensagem dele: {said}", what = crate::i18n::text(what), said = said)
}

/// What an install that ended well has to add.
pub fn remark(output: &Output) -> Option<String> {
    if output.out.contains("is running: nothing changes") || output.out.contains("The game is running") {
        return Some(tr!("Há um jogo aberto: os arquivos novos ficaram esperando. Feche o jogo e clique em Atualizar."));
    }
    output.out.contains("Update unavailable").then(|| tr!("Não deu para checar versão nova agora: ficou a que já estava."))
}

fn mark(dir: &Path) -> Vec<String> {
    let names: Vec<String> = std::fs::read(dir.join(MARK)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    // Only these two names are ever deleted, whatever the file says.
    names.into_iter().filter(|n| n == CLIENT || n == HOST).collect()
}

/// Which of the two libraries are already where the program would write them.
pub fn present(plan: &Plan) -> (bool, bool) {
    (plan.mods.join(CLIENT).is_file(), plan.host.join(HOST).is_file())
}

/// After the program ran (well or not): notes what it created, so only that is ever removed.
pub fn record(plan: &Plan, before: (bool, bool)) -> Result<(), String> {
    for (dir, name, had) in [(&plan.mods, CLIENT, before.0), (&plan.host, HOST, before.1)] {
        let mut names = mark(dir);
        if !had && dir.join(name).is_file() && !names.iter().any(|n| n == name) {
            names.push(name.into());
            let text = serde_json::to_vec(&names).map_err(|e| e.to_string())?;
            crate::cache::atomic_write(&dir.join(MARK), &text).map_err(|e| io_message(&e))?;
        }
    }
    Ok(())
}

/// Folders a 6M install of this port can be in, when the program cannot be asked.
pub fn folders(port_dir: &Path, engine: &Path, plan: Option<&Plan>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = plan.map(|p| vec![p.host.clone(), p.mods.clone()]).unwrap_or_default();
    let dir = engine.parent().unwrap_or(port_dir);
    out.extend([port_dir.join("mods"), port_dir.join("bin").join("mods"), dir.join("mods")]);
    out.extend(dir.parent().filter(|_| dir.ends_with("bin")).map(|p| p.join("mods")));
    let mut seen: Vec<String> = vec![];
    out.retain(|p| {
        let key = p.to_string_lossy().to_lowercase();
        let new = !seen.contains(&key);
        seen.push(key);
        new
    });
    out
}

pub fn owns_any(folders: &[PathBuf]) -> bool {
    folders.iter().any(|d| !mark(d).is_empty())
}

/// Removes the libraries the install created, with the program's own leftovers beside them.
pub fn remove(folders: &[PathBuf]) -> Result<(), String> {
    for dir in folders {
        let names = mark(dir);
        for name in &names {
            let file = dir.join(name);
            match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(tr!("Não deu para apagar {path}: {error}. Feche o jogo e o 6M e tente de novo.", path = file.display(), error = io_message(&e))),
                _ => {}
            }
            let beside = [format!("{name}.new"), format!("{name}.before-launcher.bak"), format!("{name}.old")];
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let found = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if beside[..2].contains(&found) || found.starts_with(&beside[2]) {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        if names.iter().any(|n| n == CLIENT) {
            for own in [".sixm-launcher-state.json", ".sixm-launcher.lock"] {
                let _ = std::fs::remove_file(dir.join(own));
            }
        }
        if !names.is_empty() {
            let _ = std::fs::remove_file(dir.join(MARK));
        }
    }
    Ok(())
}

/// The build the program recorded, only while `sixm.dll` is still that file.
fn build(mods: &Path) -> Option<u64> {
    let state: serde_json::Value = serde_json::from_slice(&std::fs::read(mods.join(".sixm-launcher-state.json")).ok()?).ok()?;
    let now = crate::install::sha256_file(&mods.join(CLIENT)).ok()?;
    (state.get("sha256")?.as_str()? == now).then(|| state.get("build")?.as_u64())?
}

#[derive(Serialize, Debug, PartialEq, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Nothing is offered: we cannot tell which program is the engine.
    NoEngine,
    NoLoader,
    Absent,
    /// Only one of the two libraries, or a new one waiting for the game to close.
    Incomplete,
    Installed,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub status: Status,
    pub build: Option<u64>,
    /// There is something of ours to take out.
    pub removable: bool,
    /// The folder is outside the port's: every port of the same engine uses it.
    pub shared: Option<String>,
    /// The engine only loads mods when started by the 6M program.
    pub only_from_6m: bool,
    /// Why the program could not say.
    pub problem: Option<String>,
}

pub fn view(port_dir: &Path, engine: &Path, checked: Option<&Checked>) -> View {
    let plan = match checked {
        Some(Checked::Ready(p)) => Some(p),
        _ => None,
    };
    let folders = folders(port_dir, engine, plan);
    let has = |name: &str| folders.iter().find(|d| d.join(name).is_file());
    let waiting = folders.iter().any(|d| d.join(format!("{CLIENT}.new")).is_file());
    let status = match (checked, has(CLIENT), has(HOST)) {
        (Some(Checked::NoLoader), ..) => Status::NoLoader,
        (_, Some(_), Some(_)) if !waiting => Status::Installed,
        (_, None, None) if !waiting => Status::Absent,
        _ => Status::Incomplete,
    };
    View {
        status,
        build: has(CLIENT).and_then(|d| build(d)),
        removable: owns_any(&folders),
        shared: plan.filter(|p| !inside(&p.host, port_dir)).map(|p| p.host.to_string_lossy().into_owned()),
        only_from_6m: plan.is_some_and(|p| p.family == "ReVIctory" || p.family == "larp with the FasterMP mod API"),
        problem: match checked {
            Some(Checked::Failed(why)) => Some(why.clone()),
            _ => None,
        },
    }
}

/// The profile the program reads instead of the user's own, so only our choices count.
pub fn profile(dir: &Path, game_exe: &Path) -> Result<PathBuf, String> {
    let file = dir.join("perfil.json");
    let text = serde_json::to_vec(&serde_json::json!({ "game": game_exe })).map_err(|e| e.to_string())?;
    crate::cache::atomic_write(&file, &text).map_err(|e| io_message(&e))?;
    Ok(file)
}

pub fn args(engine: &Path, profile: &Path, action: &str) -> Vec<OsString> {
    let nothing = profile.with_file_name("sem-outros-launchers");
    let args: [&std::ffi::OsStr; 7] = [action.as_ref(), "--runner".as_ref(), engine.as_ref(), "--profile".as_ref(), profile.as_ref(), "--americas-dir".as_ref(), nothing.as_ref()];
    args.iter().map(|a| a.to_os_string()).collect()
}

/// A folder swapped by a port update or rollback must not lose these.
pub fn ours(file_name: &str) -> bool {
    let n = file_name.to_ascii_lowercase();
    n == CLIENT || n == HOST || n.starts_with(".sixm-") || n == MARK
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    fn said(out: &str) -> Output {
        Output { ok: true, out: out.into(), err: String::new() }
    }

    fn checked(engine: &Path, runner: &Path, mods: &Path) -> Checked {
        check(&said(&format!("Runner: {} (LarpCity / larp)\nGame: x\nMods: {}\nHost: {}\n", runner.display(), mods.display(), mods.join(HOST).display())), engine)
    }

    #[test]
    fn the_engine_is_never_guessed() {
        let t = tempfile::tempdir().unwrap();
        let port = t.path().join("p");
        let launcher = port.join("Nice Launcher.exe");
        touch(&launcher, "");
        assert_eq!(engine(&port, &launcher, false), None, "nothing known beside the author's launcher");
        assert_eq!(engine(&port, &port.join("bin/kestrel.exe"), true), Some(port.join("bin/kestrel.exe")));
        touch(&port.join("bin/larp.exe"), "");
        assert_eq!(engine(&port, &launcher, false), Some(port.join("bin/larp.exe")));
        touch(&port.join("vodka.exe"), "");
        assert_eq!(engine(&port, &launcher, false), None, "two engines");
        assert_eq!(engine(&port, &port.join("vodka.exe"), false), Some(port.join("vodka.exe")));
    }

    #[test]
    fn only_the_engine_we_passed_is_accepted() {
        let t = tempfile::tempdir().unwrap();
        let port = t.path().join("p");
        let mods = port.join("mods");
        let engine = port.join("bin/larp.exe");
        assert!(matches!(checked(&engine, &engine, &mods), Checked::Ready(p) if p.host == mods && p.family == "LarpCity / larp"));
        assert!(matches!(checked(&engine, &t.path().join("other/larp.exe"), &mods), Checked::Failed(_)));
        assert!(matches!(checked(&engine, &port.join("larp.exe"), &mods), Checked::Failed(_)));
        let fail = |err: &str| check(&Output { ok: false, out: String::new(), err: err.into() }, &engine);
        assert!(matches!(fail("FasterMP Launcher: x: This runner can't load mods, so FasterMP can't run on it."), Checked::NoLoader));
        assert!(matches!(fail("FasterMP Launcher: Could not verify the FasterMP download: offline. No DLL was changed."), Checked::Failed(w) if w.contains("internet") && w.contains("offline")));
    }

    #[test]
    fn takes_out_only_what_the_install_put_in() {
        let t = tempfile::tempdir().unwrap();
        let port = t.path().join("p");
        let mods = port.join("mods");
        let exe = port.join("bin/larp.exe");
        let plan = Plan { family: "LarpCity / larp".into(), mods: mods.clone(), host: mods.clone() };
        // A host someone else put there stays.
        touch(&mods.join(HOST), "theirs");
        touch(&mods.join("other.dll"), "mod");
        let before = present(&plan);
        assert_eq!(before, (false, true));
        touch(&mods.join(CLIENT), "MZ");
        let hash = crate::install::sha256_file(&mods.join(CLIENT)).unwrap();
        touch(&mods.join(".sixm-launcher-state.json"), &format!(r#"{{"build":214,"sha256":"{hash}"}}"#));
        touch(&mods.join("sixm.dll.old3"), "o");
        record(&plan, before).unwrap();
        let v = view(&port, &exe, Some(&Checked::Ready(plan)));
        assert_eq!((v.status, v.build, v.removable, v.shared), (Status::Installed, Some(214), true, None));
        remove(&folders(&port, &exe, None)).unwrap();
        let mut left: Vec<String> = std::fs::read_dir(&mods).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["other.dll", HOST]);
        let v = view(&port, &exe, None);
        assert_eq!((v.status, v.removable), (Status::Incomplete, false));
        // A forged list never deletes anything else.
        touch(&mods.join(MARK), r#"["other.dll","..\\bin\\larp.exe"]"#);
        remove(std::slice::from_ref(&mods)).unwrap();
        assert!(mods.join("other.dll").is_file());
    }

    #[cfg(windows)]
    #[test]
    fn a_program_that_hangs_or_asks_is_closed() {
        let cmd = PathBuf::from(std::env::var("ComSpec").unwrap());
        let args = |line: &str| vec![OsString::from("/c"), line.into()];
        let done = run(&cmd, &args("echo hi& exit 1"), Duration::from_secs(20)).unwrap();
        assert!(!done.ok && done.out.contains("hi"));
        // Waiting for a key reads end of file at once instead of hanging.
        assert!(run(&cmd, &args("set /p x=?"), Duration::from_secs(20)).is_ok());
        assert!(run(&cmd, &args("ping -n 30 127.0.0.1"), Duration::from_secs(1)).err().unwrap().contains("não terminou"));
    }
}
