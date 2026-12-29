use std::io::Write;
use std::path::{Path, PathBuf};

/// What identifies the person, replaced by a placeholder: profile folder, user name, PC name.
pub struct Private {
    pub pairs: Vec<(String, &'static str)>,
}

impl Private {
    pub fn from_env() -> Private {
        let var = |k: &str| std::env::var(k).ok().filter(|v| v.len() >= 2);
        let mut pairs = Vec::new();
        // The 8.3 short form too (`JOOSIL~1`): %TEMP% and old programs write the profile that way.
        for (key, placeholder) in [("USERPROFILE", "%USERPROFILE%"), ("LOCALAPPDATA", "%LOCALAPPDATA%"), ("APPDATA", "%APPDATA%"), ("TEMP", "%TEMP%")] {
            if let Some(p) = var(key) {
                for form in [short_path(&p), Some(p)].into_iter().flatten() {
                    pairs.push((form.replace('\\', "/"), placeholder));
                    pairs.push((form, placeholder));
                }
            }
        }
        if let Some(u) = var("USERNAME") {
            pairs.push((u, "%USERNAME%"));
        }
        if let Some(c) = var("COMPUTERNAME") {
            pairs.push((c, "%COMPUTERNAME%"));
        }
        // Longest first: the profile inside %TEMP% must not leave the rest of the path half replaced.
        pairs.sort_by_key(|(v, _)| std::cmp::Reverse(v.len()));
        pairs.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
        Private { pairs }
    }
}

#[cfg(windows)]
fn short_path(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    let mut out = vec![0u16; 1024];
    let n = unsafe { GetShortPathNameW(windows::core::PCWSTR(wide.as_ptr()), Some(&mut out)) } as usize;
    (n > 0 && n < out.len()).then(|| String::from_utf16_lossy(&out[..n])).filter(|s| !s.eq_ignore_ascii_case(path))
}

#[cfg(not(windows))]
fn short_path(_: &str) -> Option<String> {
    None
}

/// `1.2.3.4` shapes become `[ip]`, unless a version is being written (`Versão do jogo: 1.0.12.0`).
fn mask_ipv4(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut last) = (0, 0);
    while i < b.len() {
        let starts = b[i].is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'.'));
        if starts {
            let mut j = i;
            let mut parts = 0;
            loop {
                let k = j;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                let ok = j > k && j - k <= 3 && text[k..j].parse::<u16>().is_ok_and(|n| n <= 255);
                if !ok {
                    parts = 0;
                    break;
                }
                parts += 1;
                if parts == 4 || j >= b.len() || b[j] != b'.' {
                    break;
                }
                j += 1;
            }
            let ends = j >= b.len() || !(b[j].is_ascii_alphanumeric() || (b[j] == b'.' && b.get(j + 1).is_some_and(u8::is_ascii_digit)));
            // Only a version label right before it, on the same line, keeps it.
            let label = text[text[..i].rfind('\n').map_or(0, |p| p + 1)..i].trim_end().trim_end_matches([':', '=']).trim_end().to_lowercase();
            let version = ["versão", "versao", "version", "versión", "versão do jogo", "versión del juego"].iter().any(|w| label.ends_with(w));
            if parts == 4 && ends && !version && !text[i..j].starts_with("127.") && &text[i..j] != "0.0.0.0" {
                out.push_str(&text[last..i]);
                out.push_str("[ip]");
                last = j;
                i = j;
                continue;
            }
            i = j.max(i + 1);
            continue;
        }
        i += 1;
    }
    out.push_str(&text[last..]);
    out
}

/// `nome@example.com` becomes `[e-mail]`.
fn mask_email(text: &str) -> String {
    let local = |c: char| c.is_ascii_alphanumeric() || "._%+-".contains(c);
    let domain = |c: char| c.is_ascii_alphanumeric() || ".-".contains(c);
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (at, _) in text.match_indices('@') {
        if at < last {
            continue;
        }
        let start = text[..at].char_indices().rev().find(|(_, c)| !local(*c)).map_or(0, |(p, c)| p + c.len_utf8());
        let end = text[at + 1..].find(|c: char| !domain(c)).map_or(text.len(), |p| at + 1 + p);
        let host = text[at + 1..end].trim_end_matches('.');
        let tld = host.rsplit_once('.').map(|(_, t)| t).unwrap_or("");
        if start < at && start >= last && host.contains('.') && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()) {
            out.push_str(&text[last..start]);
            out.push_str("[e-mail]");
            last = at + 1 + host.len();
        }
    }
    out.push_str(&text[last..]);
    out
}

fn word_char(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// Replaces `needle` ignoring ASCII case; with `whole`, only when it is not part of a longer word.
fn replace_ci(text: &str, needle: &str, with: &str, whole: bool) -> String {
    let (hay, pat) = (text.to_ascii_lowercase(), needle.to_ascii_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (i, _) in hay.match_indices(&pat) {
        if i < last {
            continue;
        }
        let end = i + pat.len();
        if whole && (word_char(text[..i].chars().next_back()) || word_char(text[end..].chars().next())) {
            continue;
        }
        out.push_str(&text[last..i]);
        out.push_str(with);
        last = end;
    }
    out.push_str(&text[last..]);
    out
}

const SECRETS: &[&str] = &["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "bearer ", "token=", "token:", "access_token", "password=", "senha=", "api_key=", "apikey=", "secret="];

fn strip_secrets(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if let Some(key) = SECRETS.iter().find(|k| lower[i..].starts_with(*k)) {
            let mut end = i + key.len();
            while text[end..].starts_with([' ', '=', ':', '"', '\'']) {
                end += 1;
            }
            let value = text[end..].find(|c: char| !(c.is_ascii_alphanumeric() || "-_./+=".contains(c))).map_or(text.len(), |n| end + n);
            if value > end {
                out.push_str(&text[i..end]);
                out.push_str("[removido]");
                i = value;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn sanitize(text: &str, private: &Private) -> String {
    let mut text = mask_ipv4(&mask_email(&strip_secrets(text)));
    for (value, placeholder) in &private.pairs {
        let whole = !value.contains(['\\', '/']);
        text = replace_ci(&text, value, placeholder, whole);
    }
    text
}

const MAX_LOG: u64 = 2 << 20;

fn tail(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(MAX_LOG))).ok()?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Zips the logs (last 2 MB of each) and the PC summary, all without personal data, into `out_dir`.
pub fn pack(logs_dir: &Path, summary: &str, out_dir: &Path, private: &Private, stamp: u64) -> Result<PathBuf, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let out = out_dir.join(format!("imagic-logs-{stamp}.zip"));
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&out).map_err(|e| e.to_string())?);
    let options = zip::write::SimpleFileOptions::default();
    let mut add = |name: &str, text: &str| -> Result<(), String> {
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(sanitize(text, private).as_bytes()).map_err(|e| e.to_string())
    };
    add("resumo.txt", summary)?;
    let mut logs: Vec<PathBuf> = std::fs::read_dir(logs_dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    logs.sort();
    for log in logs.iter().filter(|p| p.extension().is_some_and(|e| e == "log")) {
        if let (Some(name), Some(text)) = (log.file_name(), tail(log)) {
            add(&format!("logs/{}", name.to_string_lossy()), &text)?;
        }
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_version_stays_readable_in_every_language() {
        for l in crate::i18n::Lang::ALL {
            let line = crate::i18n::text_in(l, "Versão do jogo: {version}").replace("{version}", "1.0.2.1");
            assert!(mask_ipv4(&line).ends_with("1.0.2.1"), "{line}");
        }
    }
    use std::io::Read;

    fn private() -> Private {
        Private {
            pairs: vec![
                ("X:/Users/Joao".into(), "%USERPROFILE%"),
                ("X:\\Users\\Joao".into(), "%USERPROFILE%"),
                ("Joao".into(), "%USERNAME%"),
                ("DESKTOP-AB12".into(), "%COMPUTERNAME%"),
            ],
        }
    }

    #[test]
    fn removes_paths_names_and_tokens() {
        let text = "log at x:\\users\\joao\\AppData\\x.log on DESKTOP-AB12 by joao; joaozinho stays\nAuthorization: Bearer abc.DEF-123\nurl?token=ghp_123&x=1 github_pat_XYZ";
        let clean = sanitize(text, &private());
        assert!(clean.contains("%USERPROFILE%\\AppData\\x.log"), "{clean}");
        assert!(clean.contains("on %COMPUTERNAME% by %USERNAME%;"));
        assert!(clean.contains("joaozinho stays"), "only whole words are replaced");
        assert!(!clean.contains("abc.DEF") && !clean.contains("ghp_123") && !clean.contains("XYZ"), "{clean}");
        assert!(clean.contains("Bearer [removido]"));
    }

    #[test]
    fn short_profile_name_ips_and_emails_are_removed() {
        let private = Private { pairs: vec![("X:\\Users\\JOOSIL~1".into(), "%USERPROFILE%"), ("X:\\Users\\João Silva".into(), "%USERPROFILE%")] };
        let text = "temp X:\\Users\\JOOSIL~1\\AppData\\Local\\Temp\\x.dmp\nconectando 189.45.12.7:30120 e 10.0.0.2\ncontato joao.silva+jogos@example.com ok\nVersão do jogo: 1.0.12.0\nWindows 10.0.26200 driver 32.0.101.6881 em 127.0.0.1";
        let clean = sanitize(text, &private);
        assert!(clean.contains("temp %USERPROFILE%\\AppData"), "{clean}");
        assert!(clean.contains("conectando [ip]:30120 e [ip]"), "{clean}");
        assert!(clean.contains("contato [e-mail] ok"), "{clean}");
        assert!(clean.contains("1.0.12.0") && clean.contains("10.0.26200") && clean.contains("32.0.101.6881") && clean.contains("127.0.0.1"), "{clean}");
    }

    #[test]
    fn accents_next_to_an_email_or_ip_never_break_the_pack() {
        let p = Private { pairs: vec![] };
        let clean = sanitize("conexão:joão@exemplo.com.br ação 189.45.12.7 já ãããããããããããã10.1.2.3 ç", &p);
        assert!(clean.contains("[e-mail]") && !clean.contains("exemplo.com"), "{clean}");
        assert!(!clean.contains("189.45.12.7") && !clean.contains("10.1.2.3"), "{clean}");
        let clean = sanitize("Versão do jogo: 1.0.12.0\nconectado a 189.45.12.7\nversão 2 em 10.0.0.9", &p);
        assert!(clean.contains("1.0.12.0"), "{clean}");
        assert!(clean.contains("conectado a [ip]") && clean.contains("em [ip]"), "a version label on another line or further back keeps nothing: {clean}");
    }

    #[cfg(windows)]
    #[test]
    fn the_profile_short_form_is_known() {
        let p = Private::from_env();
        let profile = std::env::var("USERPROFILE").unwrap();
        assert!(p.pairs.iter().any(|(v, _)| v.eq_ignore_ascii_case(&profile)));
        assert!(p.pairs.windows(2).all(|w| w[0].0.len() >= w[1].0.len()), "longest first");
    }

    #[test]
    fn pack_zips_sanitized_logs_and_summary() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("vodka.log"), "opened X:\\Users\\Joao\\game").unwrap();
        std::fs::write(logs.join("notes.txt"), "skip").unwrap();
        let out = pack(&logs, "Placa: RTX\nPasta: X:\\Users\\Joao\\Jogos", &dir.path().join("suporte"), &private(), 42).unwrap();
        assert!(out.ends_with("imagic-logs-42.zip"));
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        assert_eq!(zip.len(), 2);
        let mut body = String::new();
        zip.by_name("logs/vodka.log").unwrap().read_to_string(&mut body).unwrap();
        assert_eq!(body, "opened %USERPROFILE%\\game");
        body.clear();
        zip.by_name("resumo.txt").unwrap().read_to_string(&mut body).unwrap();
        assert!(body.contains("%USERPROFILE%\\Jogos"));
    }
}
