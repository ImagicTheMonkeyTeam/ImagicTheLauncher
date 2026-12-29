//! Texts in the person's language. The Portuguese text is the key; the same dictionaries serve the
//! interface (`src/i18n`). Without a translation the Portuguese shows.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lang {
    Pt,
    En,
    Es,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Pt, Lang::En, Lang::Es];

    /// A Windows language tag ("pt-BR"); any other language gets English.
    pub fn of(tag: &str) -> Lang {
        let tag = tag.to_ascii_lowercase();
        match tag.get(..2) {
            Some("pt") => Lang::Pt,
            Some("es") => Lang::Es,
            _ => Lang::En,
        }
    }

    pub fn code(self) -> &'static str {
        ["pt", "en", "es"][self as usize]
    }
}

static NOW: AtomicU8 = AtomicU8::new(Lang::Pt as u8);

pub fn set(lang: Lang) {
    NOW.store(lang as u8, Ordering::Relaxed);
}

pub fn now() -> Lang {
    [Lang::Pt, Lang::En, Lang::Es][NOW.load(Ordering::Relaxed) as usize]
}

/// The language Windows shows its own screens in.
pub fn system() -> Lang {
    use windows::Win32::Globalization::GetUserDefaultUILanguage;
    // The low 10 bits are the primary language: 0x16 is Portuguese, 0x0A is Spanish.
    match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
        0x16 => Lang::Pt,
        0x0a => Lang::Es,
        _ => Lang::En,
    }
}

// The screen's dictionary too: some messages quote labels of the list of ports, which it translates.
static EN: LazyLock<HashMap<String, String>> = LazyLock::new(|| read(&[include_str!("../../src/i18n/en/front.json"), include_str!("../../src/i18n/en/backend.json")]));
static ES: LazyLock<HashMap<String, String>> = LazyLock::new(|| read(&[include_str!("../../src/i18n/es/front.json"), include_str!("../../src/i18n/es/backend.json")]));

fn read(dictionaries: &[&str]) -> HashMap<String, String> {
    dictionaries.iter().flat_map(|json| serde_json::from_str::<HashMap<String, String>>(json).unwrap_or_default()).collect()
}

pub fn text_in(lang: Lang, pt: &str) -> String {
    let words = match lang {
        Lang::Pt => return pt.into(),
        Lang::En => &EN,
        Lang::Es => &ES,
    };
    words.get(pt).cloned().unwrap_or_else(|| pt.into())
}

pub fn text(pt: &str) -> String {
    text_in(now(), pt)
}

/// Whether `message` was made from the template `pt`, in any language: code that decides by a
/// message must not depend on the one in use.
pub fn is(message: &str, pt: &str) -> bool {
    Lang::ALL.iter().any(|&lang| {
        let template = text_in(lang, pt);
        let mut parts = template.split(['{', '}']).step_by(2);
        let Some(mut rest) = parts.next().and_then(|first| message.strip_prefix(first)) else { return false };
        parts.all(|part| rest.find(part).map(|at| rest = &rest[at + part.len()..]).is_some())
    })
}

/// Portuguese and Spanish write the decimal mark as a comma.
pub fn decimal(number: String) -> String {
    match now() {
        Lang::En => number,
        _ => number.replace('.', ","),
    }
}

/// One pass over the template: a value with braces in it is never read as a placeholder.
pub fn fill(pt: &str, vars: &[(&str, String)]) -> String {
    let template = text(pt);
    let (mut out, mut rest) = (String::new(), template.as_str());
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let tail = &rest[open + 1..];
        match tail.find('}').and_then(|end| Some((end, vars.iter().find(|(k, _)| *k == &tail[..end])?))) {
            Some((end, (_, value))) => {
                out.push_str(value);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('{');
                rest = tail;
            }
        }
    }
    out + rest
}

/// `tr!("Baixando {name}…", name = port.name)`
#[macro_export]
macro_rules! tr {
    ($pt:literal) => { $crate::i18n::text($pt) };
    ($pt:literal, $($key:ident = $value:expr),+ $(,)?) => { $crate::i18n::fill($pt, &[$((stringify!($key), $value.to_string())),+]) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_template_once_and_keeps_what_it_does_not_know() {
        assert_eq!(fill("{a} e {b}: {c}", &[("a", "{b}".into()), ("b", "2".into())]), "{b} e 2: {c}");
        assert_eq!(fill("sem fim {a", &[("a", "1".into())]), "sem fim {a");
        assert_eq!(tr!("Olá {name}", name = "você"), "Olá você");
    }

    #[test]
    fn languages_we_do_not_have_get_english() {
        assert_eq!([Lang::of("pt-BR"), Lang::of("es-MX"), Lang::of("de-DE"), Lang::of("x")], [Lang::Pt, Lang::Es, Lang::En, Lang::En]);
        assert_eq!(Lang::Es.code(), "es");
    }
}
