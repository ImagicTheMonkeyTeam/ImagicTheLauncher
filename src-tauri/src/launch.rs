use std::path::{Path, PathBuf};

use crate::manifest::{OptionKind, Port};

/// A value after `set K=` for the interactive cmd: `& | < > ( ) ^ "` escaped with `^`, and `%` as
/// `%^` so `%NAME%` is never read as a variable (a lone `%` at the end stays as it is).
fn cmd_set_value(v: &str) -> String {
    let chars: Vec<char> = v.chars().collect();
    let mut out = String::with_capacity(v.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '%' && i + 1 < chars.len() {
            // The caret escapes the next character, whatever it is.
            out.extend(['%', '^', chars[i + 1]]);
            i += 2;
            continue;
        }
        if "^&|<>()\"".contains(c) {
            out.push('^');
        }
        out.push(c);
        i += 1;
    }
    out
}

/// One argument for the interactive cmd: in quotes when it has a space or a special character, and
/// each `%` outside the quotes as `%^` (inside quotes cmd still expands `%NAME%`).
fn cmd_arg(s: &str) -> String {
    if !s.is_empty() && !s.contains([' ', '&', '^', '(', ')', '<', '>', '|', '%', '!', '"', ',', ';', '=']) {
        return s.to_string();
    }
    let quoted: Vec<String> = s.replace('"', "\"\"").split('%').map(|part| format!("\"{part}\"")).collect();
    quoted.join("%^")
}

impl Plan {
    /// The exact command line and variables, as shown to the person before playing; pasted in cmd,
    /// it runs exactly this (nothing in a path is read as a command or a variable).
    pub fn text(&self) -> String {
        let line = std::iter::once(self.exe.to_string_lossy().into_owned()).chain(self.args.iter().cloned()).map(|a| cmd_arg(&a)).collect::<Vec<_>>().join(" ");
        self.set.iter().map(|(k, v)| format!("set {k}={}", cmd_set_value(v))).chain(std::iter::once(line)).collect::<Vec<_>>().join("\n")
    }
}

#[derive(Debug, PartialEq)]
pub struct Plan {
    pub exe: PathBuf,
    pub cwd: PathBuf,
    pub args: Vec<String>,
    pub set: Vec<(String, String)>,
    pub remove: Vec<String>,
    pub create: Vec<PathBuf>,
}

pub fn plan(
    port: &Port,
    game_dir: &Path,
    exe_rel: &str,
    data_dir: &Path,
    all_prefixes: &[String],
    inherited: impl Iterator<Item = String>,
    chosen: &std::collections::BTreeMap<String, String>,
) -> Option<Plan> {
    let game_exe = crate::game::game_exe(game_dir)?;
    let exe = game_dir.join(exe_rel.replace('/', "\\"));
    let parent = exe.parent()?.to_path_buf();
    let cwd = if parent.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) {
        parent.parent()?.to_path_buf()
    } else {
        parent
    };
    let port_dir = game_dir.join(&port.subdir);
    let fill = |s: &str| {
        s.replace("{gameExe}", &game_exe.to_string_lossy())
            .replace("{gameDir}", &game_dir.to_string_lossy())
            .replace("{portDir}", &port_dir.to_string_lossy())
            .replace("{dataDir}", &data_dir.to_string_lossy())
    };
    let own = &port.launch.env_prefixes;
    let foreign: Vec<&String> = all_prefixes.iter().filter(|p| !own.contains(p)).collect();
    // A runtime folder the user has not installed is left out, so the port keeps its default.
    let mut set: Vec<(String, String)> = port
        .launch
        .env
        .iter()
        .filter(|(_, v)| !v.contains("{portDir}") || Path::new(&fill(v)).exists())
        .map(|(k, v)| (k.clone(), fill(v)))
        .collect();
    let mut args: Vec<String> = port.launch.args.iter().map(|a| fill(a)).collect();
    for (option, value) in port.options.iter().filter_map(|o| Some((o, o.pick(chosen)?))) {
        match option.kind {
            OptionKind::Arg => args.extend([option.name.clone(), value.to_string()]),
            OptionKind::Flag => args.push(value.to_string()),
            OptionKind::Env => {
                set.retain(|(k, _)| !k.eq_ignore_ascii_case(&option.name));
                set.push((option.name.clone(), value.to_string()));
            }
        }
    }
    // Several ports read the same variable family; one left in the user's environment would
    // silently change a different port, so foreign prefixes are stripped before launch.
    let remove = inherited
        .filter(|k| foreign.iter().any(|p| k.to_ascii_uppercase().starts_with(&p.to_ascii_uppercase())))
        .filter(|k| !set.iter().any(|(s, _)| s.eq_ignore_ascii_case(k)))
        .collect();
    let create = set
        .iter()
        .filter(|(k, _)| k.ends_with("_DIR") || k.ends_with("_HOME"))
        .map(|(_, v)| PathBuf::from(v))
        .collect();
    Some(Plan { exe, cwd, args, set, remove, create })
}

/// Windows job object holding the port and every process it opens (the game included), so the
/// launcher can tell when the whole session ended and close all of it at once.
#[cfg(windows)]
pub struct Job(windows::Win32::Foundation::HANDLE);

// The handle is only used through the kernel calls below, which are thread-safe.
#[cfg(windows)]
unsafe impl Send for Job {}

#[cfg(windows)]
impl Job {
    pub fn new() -> Option<Job> {
        unsafe { windows::Win32::System::JobObjects::CreateJobObjectW(None, windows::core::PCWSTR::null()).ok().map(Job) }
    }

    // shortcut: a process the port opens in the first microseconds, before this call, stays outside the job; start suspended if that ever shows up.
    pub fn assign(&self, child: &std::process::Child) -> bool {
        use std::os::windows::io::AsRawHandle;
        let process = windows::Win32::Foundation::HANDLE(child.as_raw_handle());
        unsafe { windows::Win32::System::JobObjects::AssignProcessToJobObject(self.0, process).is_ok() }
    }

    pub fn active(&self) -> u32 {
        use windows::Win32::System::JobObjects::{JobObjectBasicAccountingInformation, QueryInformationJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION};
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let size = std::mem::size_of_val(&info) as u32;
        let ok = unsafe { QueryInformationJobObject(Some(self.0), JobObjectBasicAccountingInformation, &mut info as *mut _ as *mut _, size, None) };
        ok.map(|_| info.ActiveProcesses).unwrap_or(0)
    }

    /// Closing the launcher ends everything in the job.
    pub fn kill_on_close(&self) -> bool {
        use windows::Win32::System::JobObjects::{JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE};
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = std::mem::size_of_val(&info) as u32;
        unsafe { SetInformationJobObject(self.0, JobObjectExtendedLimitInformation, &info as *const _ as *const _, size).is_ok() }
    }

    /// Physical memory in use by every process in the job right now, in bytes.
    pub fn working_set(&self) -> u64 {
        use windows::Win32::System::JobObjects::{JobObjectBasicProcessIdList, QueryInformationJobObject};
        use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        // JOBOBJECT_BASIC_PROCESS_ID_LIST with room for 256 ids: two u32 counts, then the ids.
        #[repr(C)]
        struct Ids {
            assigned: u32,
            listed: u32,
            ids: [usize; 256],
        }
        let mut list = Ids { assigned: 0, listed: 0, ids: [0; 256] };
        let size = std::mem::size_of::<Ids>() as u32;
        if unsafe { QueryInformationJobObject(Some(self.0), JobObjectBasicProcessIdList, &mut list as *mut _ as *mut _, size, None) }.is_err() {
            return 0;
        }
        list.ids
            .iter()
            .take(list.listed as usize)
            .filter_map(|&id| unsafe {
                let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id as u32).ok()?;
                let mut memory = PROCESS_MEMORY_COUNTERS::default();
                let ok = K32GetProcessMemoryInfo(process, &mut memory, std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32).as_bool();
                let _ = windows::Win32::Foundation::CloseHandle(process);
                ok.then_some(memory.WorkingSetSize as u64)
            })
            .sum()
    }

    pub fn terminate(&self) -> bool {
        unsafe { windows::Win32::System::JobObjects::TerminateJobObject(self.0, 1).is_ok() }
    }
}

#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(not(windows))]
pub struct Job;

#[cfg(not(windows))]
impl Job {
    pub fn new() -> Option<Job> {
        None
    }
    pub fn assign(&self, _: &std::process::Child) -> bool {
        false
    }
    pub fn active(&self) -> u32 {
        0
    }
    pub fn kill_on_close(&self) -> bool {
        false
    }
    pub fn working_set(&self) -> u64 {
        0
    }
    pub fn terminate(&self) -> bool {
        false
    }
}

/// `Some(message)` when the port's exe is no longer the one we installed (antivirus, another
/// program or a manual copy changed it). Installs from before the hash was recorded are not checked.
pub fn exe_changed(exe: &Path, recorded: Option<&str>) -> Option<String> {
    let recorded = recorded?;
    match crate::install::sha256_file(exe) {
        Ok(now) if now.eq_ignore_ascii_case(recorded) => None,
        Ok(_) => Some(tr!("O executável do port mudou desde a instalação (antivírus, outro programa ou uma cópia por cima). Repare para baixar de novo da release oficial e conferir.")),
        Err(_) => Some(tr!("O executável do port sumiu ou não abre (o antivírus pode ter apagado). Repare para baixar de novo da release oficial.")),
    }
}

/// `Some(message)` when a program or library the port shipped (DLL, .asi, another .exe) is no longer
/// the one installed. Only installs whose list has the hashes are checked.
pub fn files_changed(port_dir: &Path) -> Option<String> {
    let changed = crate::install::changed_binaries(port_dir);
    (!changed.is_empty()).then(|| {
        let shown: Vec<&str> = changed.iter().take(3).map(String::as_str).collect();
        let mut files = shown.join(", ");
        if changed.len() > 3 {
            files = tr!("{files} e mais {count}", files = files, count = changed.len() - 3);
        }
        tr!("Arquivos do port mudaram desde a instalação ({files}): antivírus, outro programa ou uma cópia por cima. Repare para baixar de novo da release oficial e conferir.", files = files)
    })
}

pub fn spawn(plan: &Plan, log: &Path) -> Result<(std::process::Child, Option<Job>), String> {
    if !plan.exe.is_file() {
        return Err(tr!("O executável do port não foi encontrado. Instale de novo."));
    }
    for dir in &plan.create {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Some(parent) = log.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let out = std::fs::File::create(log).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut command = std::process::Command::new(&plan.exe);
    command.args(&plan.args).current_dir(&plan.cwd).stdout(out).stderr(err).stdin(std::process::Stdio::null());
    for k in &plan.remove {
        command.env_remove(k);
    }
    command.envs(plan.set.iter().map(|(k, v)| (k, v)));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let child = command.spawn().map_err(|e| crate::crash::spawn_error(&e))?;
    let job = Job::new().filter(|j| j.assign(&child));
    Ok((child, job))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;

    #[test]
    fn exe_hash_is_checked_against_install() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("p.exe");
        std::fs::write(&exe, b"abc").unwrap();
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(exe_changed(&exe, Some(sha)), None);
        assert_eq!(exe_changed(&exe, None), None, "old installs without a hash are not blocked");
        std::fs::write(&exe, b"").unwrap();
        assert!(exe_changed(&exe, Some(sha)).unwrap().contains("mudou"));
        std::fs::remove_file(&exe).unwrap();
        assert!(exe_changed(&exe, Some(sha)).unwrap().contains("sumiu"));
    }

    #[cfg(windows)]
    #[test]
    fn job_object_closes_the_port_and_its_children() {
        let dir = tempfile::tempdir().unwrap();
        let cmd = PathBuf::from(std::env::var("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32").join("cmd.exe");
        // cmd starts ping as a child: closing must take both.
        let plan = Plan { exe: cmd, cwd: dir.path().into(), args: vec!["/c".into(), "ping -n 30 127.0.0.1 >nul".into()], set: vec![], remove: vec![], create: vec![] };
        let (mut child, job) = spawn(&plan, &dir.path().join("p.log")).unwrap();
        let job = job.expect("job object");
        let start = std::time::Instant::now();
        while job.active() < 2 && start.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(job.active() >= 2, "cmd and ping (and the console host) are all in the job");
        assert!(job.working_set() > 1 << 20, "memory of the whole tree");
        assert!(job.terminate());
        child.wait().unwrap();
        let start = std::time::Instant::now();
        while job.active() > 0 && start.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(job.active(), 0);
    }

    #[test]
    fn builds_isolated_launch_plan() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("g");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
        let raw = br#"{"version":1,"ports":[{"id":"p","name":"P","repo":"a/p","subdir":"p",
            "variants":{"any":{"asset":"p.zip"}},
            "launch":{"args":["run","{gameExe}","--execute"],"env":{"LARP_DATA_DIR":"{dataDir}\\p","LARP_DLSS_PATH":"{portDir}\\dlss"},"envPrefixes":["LARP_"]}},
            {"id":"q","name":"Q","repo":"a/q","variants":{"any":{"asset":"q.zip"}},"launch":{"envPrefixes":["CLANCY_"]}}]}"#;
        let m = Manifest::parse(raw).unwrap();
        let data = root.path().join("data");
        let inherited = ["CLANCY_DLSS_PATH", "LARP_CACHE_DIR", "PATH"].map(String::from);
        let plan = plan(m.port("p").unwrap(), &game, "p/bin/larp.exe", &data, &m.env_prefixes(), inherited.into_iter(), &Default::default()).unwrap();
        assert_eq!(plan.cwd, game.join("p"));
        assert_eq!(plan.args[1], game.join("game_scarlett_master.exe").to_string_lossy());
        assert_eq!(plan.remove, ["CLANCY_DLSS_PATH"]);
        assert_eq!(plan.set, [("LARP_DATA_DIR".to_string(), format!("{}\\p", data.display()))]);
        assert_eq!(plan.create.len(), 1);
        assert!(super::plan(m.port("p").unwrap(), root.path(), "x.exe", &data, &[], std::iter::empty(), &Default::default()).is_none());
        std::fs::create_dir_all(game.join("p").join("dlss")).unwrap();
        let plan = super::plan(m.port("p").unwrap(), &game, "p/bin/larp.exe", &data, &[], std::iter::empty(), &Default::default()).unwrap();
        assert!(plan.set.iter().any(|(k, _)| k == "LARP_DLSS_PATH"), "installed runtime folder is passed to the port");
    }

    #[test]
    fn chosen_options_go_where_the_author_documents_them() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("game_scarlett_master.exe"), b"MZ").unwrap();
        let raw = br#"{"version":1,"ports":[{"id":"p","name":"P","repo":"a/p","variants":{"any":{"asset":"p.zip"}},
            "launch":{"args":["run","{gameExe}","--execute"],"env":{"LARP_FRAME_RATE":"30"},"envPrefixes":["LARP_"]},
            "options":[
              {"key":"console","label":"Console","kind":"arg","name":"--console","values":[{"value":"series-s","label":"S"},{"value":"series-x","label":"X"}],"source":"L1"},
              {"key":"fps","label":"FPS","kind":"env","name":"LARP_FRAME_RATE","values":[{"value":"60","label":"60"}],"source":"L2"},
              {"key":"hdr","label":"HDR","kind":"env","name":"LARP_HDR","values":[{"value":"1","label":"Sim"}],"source":"L3"},
              {"key":"tier","label":"T","kind":"flag","values":[{"value":"--series-x","label":"X"}],"source":"L4"}]}]}"#;
        let m = Manifest::parse(raw).unwrap();
        let p = m.port("p").unwrap();
        let data = root.path().join("d");
        let chosen: std::collections::BTreeMap<String, String> =
            [("console", "series-s"), ("fps", "60"), ("hdr", "rm -rf"), ("tier", "--series-x"), ("ghost", "1")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        let plan = super::plan(p, root.path(), "p/p.exe", &data, &[], std::iter::empty(), &chosen).unwrap();
        assert_eq!(plan.args[3..], ["--console", "series-s", "--series-x"]);
        assert_eq!(plan.set, [("LARP_FRAME_RATE".to_string(), "60".to_string())], "chosen value replaces the recipe's; unlisted value ignored");
        let text = plan.text();
        assert!(text.starts_with("set LARP_FRAME_RATE=60\n"), "{text}");
        assert!(text.ends_with("--execute --console series-s --series-x"), "{text}");
        let none = super::plan(p, root.path(), "p/p.exe", &data, &[], std::iter::empty(), &Default::default()).unwrap();
        assert_eq!(none.args.len(), 3);
        assert_eq!(none.set, [("LARP_FRAME_RATE".to_string(), "30".to_string())]);
        let odd = Plan { exe: "E:\\Jogo & Mods\\p.exe".into(), cwd: "E:\\".into(), args: vec!["a(1)".into(), "x".into(), "".into()], set: vec![], remove: vec![], create: vec![] };
        assert_eq!(odd.text(), "\"E:\\Jogo & Mods\\p.exe\" \"a(1)\" x \"\"", "cmd-special characters are quoted");
        let spaced = Plan { exe: "E:\\Jogo\\p\\Port Launcher.exe".into(), cwd: "E:\\".into(), args: vec![], set: vec![], remove: vec![], create: vec![] };
        assert_eq!(spaced.text(), "\"E:\\Jogo\\p\\Port Launcher.exe\"", "a name with a space is one argument");
        let set = Plan {
            exe: "E:\\100% Jogos\\%USERNAME%\\p.exe".into(),
            cwd: "E:\\".into(),
            args: vec![],
            set: vec![("LARP_DLSS_PATH".into(), "E:\\Jogos & Mods (2)\\%TEMP%\\dlss".into())],
            remove: vec![],
            create: vec![],
        };
        assert_eq!(
            set.text(),
            "set LARP_DLSS_PATH=E:\\Jogos ^& Mods ^(2^)\\%^TEMP%^\\dlss\n\"E:\\100\"%^\" Jogos\\\"%^\"USERNAME\"%^\"\\p.exe\"",
            "& and % never run or expand when pasted in cmd"
        );
    }
}
