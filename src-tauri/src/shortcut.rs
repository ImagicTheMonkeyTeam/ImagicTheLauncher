//! "Jogar <port>" on the desktop: a .lnk that opens the launcher with `--play <id>`.

use std::path::{Path, PathBuf};

/// The port id of `--play <id>` (or `--play=<id>`). Command line text is hostile: only the shape of
/// an id passes here, and the caller still looks it up in the manifest.
pub fn play_arg(args: &[String]) -> Option<String> {
    let mut rest = args.iter().skip(1);
    while let Some(a) = rest.next() {
        let value = match a.as_str() {
            "--play" => rest.next().map(String::as_str),
            a => a.strip_prefix("--play="),
        };
        if let Some(v) = value {
            return valid_id(v).then(|| v.to_string());
        }
    }
    None
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && !id.starts_with('-') && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

pub fn arguments(id: &str) -> String {
    format!("--play {id}")
}

pub fn file_name(port_name: &str) -> String {
    let clean: String = port_name.chars().filter(|c| !c.is_control() && !"\\/:*?\"<>|".contains(*c)).take(80).collect();
    format!("Jogar {}.lnk", clean.trim().trim_end_matches('.'))
}

/// The person's desktop, wherever Windows put it (OneDrive included).
#[cfg(windows)]
pub fn desktop() -> Result<PathBuf, String> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let found = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).map_err(|e| tr!("O Windows não disse onde fica a área de trabalho: {error}", error = e))?;
        let path = found.to_string();
        CoTaskMemFree(Some(found.0.cast()));
        path.map(PathBuf::from).map_err(|e| e.to_string())
    }
}

#[cfg(windows)]
fn with_com<T>(work: impl FnOnce() -> windows::core::Result<T>) -> windows::core::Result<T> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    unsafe {
        let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let out = work();
        if started {
            CoUninitialize();
        }
        out
    }
}

/// The arguments saved in a shortcut, to tell ours from a file the person made with the same name.
#[cfg(windows)]
fn read_arguments(lnk: &Path) -> Option<String> {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    with_com(|| unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?.Load(&HSTRING::from(lnk), STGM_READ)?;
        let mut buf = [0u16; 1024];
        link.GetArguments(&mut buf)?;
        let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Ok(String::from_utf16_lossy(&buf[..end]))
    })
    .ok()
}

/// Writes `<dir>\Jogar <port>.lnk` pointing at `target` with the launcher's own icon. A file with that
/// name that is not this port's shortcut stays as it is.
#[cfg(windows)]
pub fn create(dir: &Path, port_name: &str, target: &Path, id: &str) -> Result<PathBuf, String> {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    let lnk = dir.join(file_name(port_name));
    if lnk.exists() && read_arguments(&lnk).as_deref() != Some(arguments(id).as_str()) {
        return Err(tr!("Já existe outro arquivo em {path}. Renomeie ou apague e tente de novo.", path = lnk.display()));
    }
    with_com(|| unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target))?;
        link.SetArguments(&HSTRING::from(arguments(id)))?;
        link.SetIconLocation(&HSTRING::from(target), 0)?;
        if let Some(folder) = target.parent() {
            link.SetWorkingDirectory(&HSTRING::from(folder))?;
        }
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(lnk.as_path()), true)
    })
    .map_err(|e| tr!("Não foi possível criar o atalho: {error}", error = e))?;
    Ok(lnk)
}

#[cfg(not(windows))]
pub fn desktop() -> Result<PathBuf, String> {
    Err(tr!("Atalho só no Windows."))
}

#[cfg(not(windows))]
pub fn create(_: &Path, _: &str, _: &Path, _: &str) -> Result<PathBuf, String> {
    Err(tr!("Atalho só no Windows."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_well_formed_id_comes_out_of_the_command_line() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(play_arg(&args(&["l.exe", "--play", "clancy-larp"])).as_deref(), Some("clancy-larp"));
        assert_eq!(play_arg(&args(&["l.exe", "--x", "--play=vodka"])).as_deref(), Some("vodka"));
        for bad in [&["l.exe", "--play"][..], &["l.exe", "--play", "..\\x"], &["l.exe", "--play", "a b"], &["l.exe", "--play", "--force"], &["l.exe", "--play="], &["--play", "x"]] {
            assert_eq!(play_arg(&args(bad)), None, "{bad:?}");
        }
        assert_eq!(file_name("A/B: C?."), "Jogar AB C.lnk");
    }

    #[cfg(windows)]
    #[test]
    fn creates_the_shortcut_and_never_takes_over_another_file() {
        let dir = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        let lnk = create(dir.path(), "VODKA", &exe, "vodka").unwrap();
        assert_eq!(lnk, dir.path().join("Jogar VODKA.lnk"));
        assert_eq!(read_arguments(&lnk).as_deref(), Some("--play vodka"));
        assert!(create(dir.path(), "VODKA", &exe, "vodka").is_ok(), "ours is written again");
        assert!(create(dir.path(), "VODKA", &exe, "other").unwrap_err().contains("Já existe"));
        std::fs::write(dir.path().join("Jogar X.lnk"), b"mine").unwrap();
        assert!(create(dir.path(), "X", &exe, "x").is_err());
        assert_eq!(std::fs::read(dir.path().join("Jogar X.lnk")).unwrap(), b"mine");
    }
}
