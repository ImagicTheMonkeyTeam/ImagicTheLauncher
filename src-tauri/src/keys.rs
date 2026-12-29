//! Editor das teclas de um port: lê e altera o `controls.ini` ou o `bindings.ini` dele.
//! Só mudam as linhas editadas; comentários, ordem, chaves desconhecidas, codificação e fim de
//! linha ficam como estão.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// `controls.ini`: comentário com `;` ou `#`, sem tecla é `none`, linha que falta vale o padrão.
    Controls,
    /// `bindings.ini`: comentário com `#`, linha que falta é sem tecla, um nome errado desliga tudo.
    Darner,
    /// `bindings.ini` com os nomes do lnx-xsp.
    Lnx,
}

fn all_mouse() -> Vec<u8> {
    vec![1, 2, 4, 5, 6]
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Keys {
    pub format: Format,
    /// Onde o arquivo pode estar, na ordem em que o port procura (modelos como em `saves`).
    pub paths: Vec<String>,
    /// Botões do mouse que o port aceita no arquivo (códigos do Windows).
    #[serde(default = "all_mouse")]
    pub mouse: Vec<u8>,
    /// Perfil que o port assume sem a linha `profile`; só ports com perfis.
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub sensitivity: Option<Number>,
    /// Nome da linha que inverte o eixo vertical.
    #[serde(default)]
    pub invert: Option<String>,
    #[serde(default)]
    pub note: String,
    pub actions: Vec<Action>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Number {
    pub name: String,
    pub default: f64,
    pub min: f64,
    pub max: f64,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Action {
    pub id: String,
    pub label: String,
    /// Teclas do padrão documentado ("Shift, Enter"); vazio é sem tecla.
    #[serde(default)]
    pub default: String,
    /// Só teclas repetidas dentro do mesmo grupo geram aviso (a pé, no veículo...).
    #[serde(default)]
    pub group: String,
    /// Outros nomes que o port aceita na linha, e que valem antes de `id`.
    #[serde(default)]
    pub aliases: Vec<String>,
}

/// Campo que esta versão não entende é ignorado, sem derrubar o port.
pub fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Keys>, D::Error> {
    let raw = serde_json::Value::deserialize(d)?;
    Ok(Keys::deserialize(raw).ok())
}

impl Keys {
    pub fn valid(&self, prefixes: &[String]) -> bool {
        let word = |s: &str| !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        !self.paths.is_empty()
            && self.paths.iter().all(|p| p.to_ascii_lowercase().ends_with(".ini") && crate::saves::valid_template(p, prefixes))
            && !self.actions.is_empty()
            && self.actions.iter().all(|a| {
                word(&a.id) && !a.label.is_empty() && a.aliases.iter().all(|x| word(x)) && split(&a.default).all(|k| parse(self.format, k).is_some())
            })
            && self.sensitivity.as_ref().is_none_or(|n| word(&n.name) && n.min > 0.0 && n.max >= n.min)
            && self.invert.as_deref().is_none_or(word)
    }

    /// O primeiro caminho que já existe; sem nenhum, o primeiro que dá para montar.
    pub fn file(&self, port_dir: &Path, env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
        let all: Vec<PathBuf> = self.paths.iter().filter_map(|t| crate::saves::resolve(std::slice::from_ref(t), port_dir, &env)).collect();
        all.iter().find(|p| p.is_file()).or(all.first()).cloned()
    }
}

// Nomes comuns aos três formatos, depois os de cada um. O primeiro de cada código é o gravado.
const COMMON: &[(u8, &str)] = &[
    (1, "Mouse1"), (2, "Mouse2"), (4, "Mouse3"), (5, "Mouse4"), (6, "Mouse5"),
    // A roda só aparece em arquivo escrito à mão; a captura não a grava.
    (0x0E, "WheelUp"), (0x0F, "WheelDown"),
    (0x08, "Backspace"), (0x09, "Tab"), (0x0D, "Enter"), (0x10, "Shift"), (0x11, "Ctrl"), (0x12, "Alt"),
    (0x1B, "Esc"), (0x20, "Space"), (0x25, "Left"), (0x26, "Up"), (0x27, "Right"), (0x28, "Down"),
];
const NAMED: &[(u8, &str)] = &[
    (0x14, "CapsLock"), (0x21, "PageUp"), (0x22, "PageDown"), (0x23, "End"), (0x24, "Home"), (0x2D, "Insert"), (0x2E, "Delete"),
    (0xA0, "LShift"), (0xA1, "RShift"), (0xA2, "LCtrl"), (0xA3, "RCtrl"), (0xA4, "LAlt"), (0xA5, "RAlt"),
    (0xBA, "Semicolon"), (0xBB, "Equals"), (0xBC, "Comma"), (0xBD, "Minus"), (0xBE, "Period"), (0xBF, "Slash"),
    (0xDB, "LBracket"), (0xDC, "Backslash"), (0xDD, "RBracket"), (0xDE, "Quote"),
];
const CONTROLS_ONLY: &[(u8, &str)] =
    &[(0xC0, "Grave"), (0x6A, "NumMultiply"), (0x6B, "NumAdd"), (0x6D, "NumSubtract"), (0x6E, "NumDecimal"), (0x6F, "NumDivide")];
const LNX_ONLY: &[(u8, &str)] = &[(0xC0, "Tilde"), (0x6A, "Multiply"), (0x6B, "Add"), (0x6D, "Subtract"), (0x6E, "Decimal"), (0x6F, "Divide")];

fn table(format: Format) -> impl Iterator<Item = &'static (u8, &'static str)> {
    let (named, own): (&[_], &[_]) = match format {
        Format::Controls => (NAMED, CONTROLS_ONLY),
        Format::Lnx => (NAMED, LNX_ONLY),
        Format::Darner => (&[], &[]),
    };
    COMMON.iter().chain(named).chain(own)
}

/// O nome que o port entende para um código do Windows; o que não tem nome vai em hexadecimal.
pub fn name(format: Format, vk: u8) -> String {
    if vk.is_ascii_digit() || vk.is_ascii_uppercase() {
        return char::from(vk).to_string();
    }
    let numbered = match (vk, format) {
        (0x60..=0x69, Format::Controls) => Some(format!("Num{}", vk - 0x60)),
        (0x60..=0x69, Format::Lnx) => Some(format!("Numpad{}", vk - 0x60)),
        (0x70..=0x7B, Format::Controls | Format::Lnx) => Some(format!("F{}", vk - 0x6F)),
        _ => None,
    };
    numbered.or_else(|| table(format).find(|(v, _)| *v == vk).map(|(_, n)| n.to_string())).unwrap_or_else(|| format!("0x{vk:02X}"))
}

fn parse(format: Format, text: &str) -> Option<u8> {
    let text = text.trim();
    if let [c] = text.as_bytes() {
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase());
        }
    }
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        return u8::from_str_radix(hex, 16).ok();
    }
    (1..=0xFEu8).find(|vk| name(format, *vk).eq_ignore_ascii_case(text))
}

fn split(value: &str) -> impl Iterator<Item = &str> {
    value.split(',').map(str::trim).filter(|k| !k.is_empty() && !k.eq_ignore_ascii_case("none") && !k.eq_ignore_ascii_case("unbound"))
}

fn canonical(format: Format, value: &str) -> Vec<String> {
    split(value).map(|k| parse(format, k).map_or_else(|| k.to_string(), |vk| name(format, vk))).collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Encoding {
    /// Um byte por caractere: o que não é ASCII volta byte a byte, seja UTF-8 ou a página do Windows.
    Bytes,
    Utf16Le,
    Utf16Be,
}

const UNREADABLE: &str = /* t */ "Não entendemos este arquivo, então não vamos mexer nele.";
const OFF: &str = "#off ";

struct Ini {
    format: Format,
    encoding: Encoding,
    /// Cada linha com o seu fim de linha.
    lines: Vec<String>,
}

/// `nome = valor` de uma linha: o nome e onde o valor começa e termina.
fn entry(format: Format, line: &str) -> Option<(&str, usize, usize)> {
    let comment: &[char] = if format == Format::Controls { &[';', '#'] } else { &['#'] };
    let end = line.find(comment).unwrap_or(line.len());
    let (name, value) = line[..end].split_once('=')?;
    let start = name.len() + 1;
    let lead = value.len() - value.trim_start().len();
    let trimmed = value.trim();
    let from = if trimmed.is_empty() { start } else { start + lead };
    Some((name.trim().trim_start_matches(['\u{feff}', '\u{ef}', '\u{bb}', '\u{bf}']).trim(), from, from + trimmed.len()))
}

fn bare(line: &str) -> &str {
    line.trim_start_matches(['\u{feff}', '\u{ef}', '\u{bb}', '\u{bf}']).trim()
}

impl Ini {
    fn read(format: Format, bytes: &[u8]) -> Result<Ini, String> {
        if bytes.len() > 256 * 1024 {
            return Err(UNREADABLE.into());
        }
        let utf16 = |encoding, word: fn([u8; 2]) -> u16| {
            let units = bytes.as_chunks::<2>().0.iter().map(|&c| word(c));
            let text: Result<String, _> = char::decode_utf16(units).collect();
            text.ok().filter(|_| bytes.len().is_multiple_of(2)).map(|t| (encoding, t)).ok_or(UNREADABLE)
        };
        let (encoding, text) = match bytes {
            [0xFF, 0xFE, ..] => utf16(Encoding::Utf16Le, u16::from_le_bytes)?,
            [0xFE, 0xFF, ..] => utf16(Encoding::Utf16Be, u16::from_be_bytes)?,
            _ => (Encoding::Bytes, bytes.iter().map(|&b| char::from(b)).collect()),
        };
        let ini = Ini { format, encoding, lines: text.split_inclusive('\n').map(String::from).collect() };
        let comment: &[char] = if format == Format::Controls { &[';', '#'] } else { &['#'] };
        let strange = text.contains('\0')
            || ini.lines.iter().any(|l| {
                let code = bare(l.split(comment).next().unwrap_or(""));
                !code.is_empty() && !code.starts_with('[') && !code.contains('=')
            });
        if strange {
            return Err(UNREADABLE.into());
        }
        Ok(ini)
    }

    fn bytes(&self) -> Vec<u8> {
        let text = self.lines.concat();
        match self.encoding {
            Encoding::Bytes => text.chars().map(|c| c as u8).collect(),
            Encoding::Utf16Le => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            Encoding::Utf16Be => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        }
    }

    /// Onde a seção `[pad]` (botões do controle) começa: dali em diante nada é nosso.
    fn end(&self) -> usize {
        self.lines.iter().position(|l| bare(l).eq_ignore_ascii_case("[pad]")).unwrap_or(self.lines.len())
    }

    fn find(&self, key: &str) -> Vec<usize> {
        (0..self.end()).filter(|&i| entry(self.format, &self.lines[i]).is_some_and(|(n, ..)| n.eq_ignore_ascii_case(key))).collect()
    }

    /// O valor de uma linha; no `controls.ini` a última vale, no `bindings.ini` todas somam.
    fn value(&self, key: &str) -> Option<String> {
        let found = self.find(key);
        let mut values = found.iter().filter_map(|&i| entry(self.format, &self.lines[i]).map(|(_, from, to)| &self.lines[i][from..to]));
        match self.format {
            Format::Controls => values.rfind(|v| !v.is_empty()).map(String::from),
            _ => (!found.is_empty()).then(|| values.collect::<Vec<_>>().join(", ")),
        }
    }

    /// O nome que está valendo para a ação: um apelido presente vence o nome principal.
    fn named<'a>(&self, action: &'a Action) -> &'a str {
        action.aliases.iter().find(|a| !self.find(a).is_empty()).unwrap_or(&action.id)
    }

    /// Troca o valor na primeira linha de `key` (as repetidas viram comentário) ou cria a linha.
    fn set(&mut self, key: &str, value: &str) {
        let found = self.find(key);
        let Some((&first, rest)) = found.split_first() else {
            let lf = self.lines.iter().any(|l| l.ends_with('\n')) && !self.lines.iter().any(|l| l.ends_with("\r\n"));
            let eol = if lf { "\n" } else { "\r\n" };
            let line = format!("{key} = {value}");
            // A linha que nós mesmos desligamos volta no lugar dela.
            let off = format!("{OFF}{key} =").to_ascii_lowercase();
            if let Some(i) = (0..self.end()).find(|&i| self.lines[i].to_ascii_lowercase().starts_with(&off)) {
                let end = &self.lines[i][self.lines[i].trim_end_matches(['\r', '\n']).len()..];
                self.lines[i] = format!("{line}{end}");
                return;
            }
            let at = self.end();
            if at > 0 && !self.lines[at - 1].ends_with('\n') {
                self.lines[at - 1].push_str(eol);
            }
            self.lines.insert(at, format!("{line}{eol}"));
            return;
        };
        if let Some((_, from, to)) = entry(self.format, &self.lines[first]) {
            let space = if from > 0 && self.lines[first][..from].ends_with('=') { " " } else { "" };
            self.lines[first].replace_range(from..to, &format!("{space}{value}"));
        }
        for &i in rest {
            self.off_line(i);
        }
    }

    fn off_line(&mut self, i: usize) {
        let line = self.lines[i].trim_start_matches(['\u{feff}', '\u{ef}', '\u{bb}', '\u{bf}']);
        let mark = &self.lines[i][..self.lines[i].len() - line.len()];
        self.lines[i] = format!("{mark}{OFF}{line}");
    }

    fn off(&mut self, key: &str) {
        for i in self.find(key) {
            self.off_line(i);
        }
    }
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    pub label: String,
    pub group: String,
    pub keys: Vec<String>,
    pub default: Vec<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub path: String,
    pub exists: bool,
    pub problem: Option<String>,
    pub note: String,
    pub mouse: Vec<u8>,
    pub rows: Vec<Row>,
    pub sensitivity: Option<Number>,
    /// Valor no arquivo ou o padrão.
    pub sensitivity_value: Option<f64>,
    pub invert: Option<bool>,
    /// Outros ports instalados que leem este mesmo arquivo.
    pub shared: Vec<String>,
}

fn truthy(v: &str) -> bool {
    ["1", "on", "true", "yes"].iter().any(|t| v.eq_ignore_ascii_case(t))
}

pub fn view(keys: &Keys, file: &Path) -> View {
    let mut view = View {
        path: file.to_string_lossy().into_owned(),
        exists: file.is_file(),
        shared: vec![],
        problem: None,
        note: keys.note.clone(),
        mouse: keys.mouse.clone(),
        rows: vec![],
        sensitivity: keys.sensitivity.clone(),
        sensitivity_value: None,
        invert: None,
    };
    if !view.exists {
        return view;
    }
    let ini = match std::fs::read(file).map_err(|e| crate::install::io_message(&e)).and_then(|b| Ini::read(keys.format, &b)) {
        Ok(ini) => ini,
        Err(e) => {
            view.problem = Some(e);
            return view;
        }
    };
    view.rows = keys
        .actions
        .iter()
        .map(|a| {
            // Linha que falta: o padrão no `controls.ini`, nada no `bindings.ini`.
            let missing = if keys.format == Format::Controls { a.default.clone() } else { String::new() };
            Row {
                id: a.id.clone(),
                label: a.label.clone(),
                group: a.group.clone(),
                keys: canonical(keys.format, &ini.value(ini.named(a)).unwrap_or(missing)),
                default: canonical(keys.format, &a.default),
            }
        })
        .collect();
    view.sensitivity_value = keys.sensitivity.as_ref().map(|n| ini.value(&n.name).and_then(|v| v.parse().ok()).unwrap_or(n.default));
    view.invert = keys.invert.as_ref().map(|n| ini.value(n).is_some_and(|v| truthy(&v)));
    view
}

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Change {
    Bind { action: String, vk: u8 },
    Clear { action: String },
    Default { action: String },
    Sensitivity { value: f64 },
    Invert { value: bool },
}

/// Nos ports com perfis, mexer numa tecla vira o perfil "custom", como no menu deles. Só é seguro
/// quando o arquivo lista todas as teclas: o que faltasse mudaria de padrão junto.
fn to_custom(keys: &Keys, ini: &mut Ini) -> Result<(), String> {
    let Some(default) = &keys.profile else { return Ok(()) };
    let current = ini.value("profile").map(|p| p.to_ascii_lowercase());
    if current.as_deref() == Some("custom") || (current.is_none() && default != "classic") {
        return Ok(());
    }
    if keys.actions.iter().any(|a| ini.find(ini.named(a)).is_empty()) {
        return Err(tr!("Este arquivo não lista todas as teclas, e mudar uma aqui trocaria outras junto. Abra o port, mude uma tecla pelo menu dele e volte."));
    }
    if current.is_some() {
        ini.set("profile", "custom");
    }
    Ok(())
}

fn apply(keys: &Keys, ini: &mut Ini, change: &Change) -> Result<(), String> {
    let action = |id: &str| keys.actions.iter().find(|a| a.id == id).ok_or_else(|| tr!("Essa ação não existe neste port."));
    let bind = |ini: &mut Ini, a: &Action, value: &str| -> Result<(), String> {
        let key = ini.named(a).to_string();
        // Já vale o padrão: não há o que gravar.
        if keys.format == Format::Controls && ini.find(&key).is_empty() && canonical(keys.format, value) == canonical(keys.format, &a.default) {
            return Ok(());
        }
        to_custom(keys, ini)?;
        match (value.is_empty(), keys.format) {
            (true, Format::Controls) => ini.set(&key, "none"),
            (true, _) => ini.off(&key),
            (false, _) => ini.set(&key, value),
        }
        Ok(())
    };
    match change {
        Change::Bind { action: id, vk } => {
            let mouse = [1, 2, 4, 5, 6].contains(vk);
            // 0, Esc (cancela), teclas do Windows e a do editor de texto não valem.
            if matches!(vk, 0 | 3 | 0x1B | 0x5B..=0x5D | 0xE5 | 0xFF) || (mouse && !keys.mouse.contains(vk)) {
                return Err(tr!("Este port não aceita essa tecla."));
            }
            bind(ini, action(id)?, &name(keys.format, *vk))
        }
        Change::Clear { action: id } => bind(ini, action(id)?, ""),
        Change::Default { action: id } => {
            let a = action(id)?;
            bind(ini, a, &canonical(keys.format, &a.default).join(", "))
        }
        Change::Sensitivity { value } => {
            let n = keys.sensitivity.as_ref().ok_or_else(|| tr!("Este port não tem essa opção."))?;
            if !(n.min..=n.max).contains(value) {
                return Err(tr!("A sensibilidade vai de {min} a {max}.", min = n.min, max = n.max));
            }
            ini.set(&n.name, &value.to_string());
            Ok(())
        }
        Change::Invert { value } => {
            let n = keys.invert.as_ref().ok_or_else(|| tr!("Este port não tem essa opção."))?;
            ini.set(n, if *value { "1" } else { "0" });
            Ok(())
        }
    }
}

/// Grava uma mudança. Antes da primeira, o arquivo é copiado para `<nome>.original`.
pub fn change(keys: &Keys, file: &Path, change: &Change) -> Result<(), String> {
    let io = |e: std::io::Error| crate::install::io_message(&e);
    if !file.is_file() {
        return Err(tr!("O arquivo de teclas ainda não existe."));
    }
    let before = std::fs::read(file).map_err(io)?;
    let mut ini = Ini::read(keys.format, &before)?;
    apply(keys, &mut ini, change)?;
    let after = ini.bytes();
    if after == before {
        return Ok(());
    }
    let copy = PathBuf::from(format!("{}.original", file.display()));
    if !copy.exists() {
        crate::cache::atomic_write(&copy, &before).map_err(io)?;
    }
    crate::cache::atomic_write(file, &after).map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(format: Format, profile: Option<&str>) -> Keys {
        let action = |id: &str, default: &str, aliases: &[&str]| Action {
            id: id.into(),
            label: id.into(),
            default: default.into(),
            group: String::new(),
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
        };
        let (jump, run) = if format == Format::Controls { ("jump", "sprint") } else { ("X", "A") };
        Keys {
            format,
            paths: vec![r"{portDir}\controls.ini".into()],
            mouse: all_mouse(),
            profile: profile.map(String::from),
            sensitivity: Some(Number { name: "sensitivity".into(), default: 1.0, min: 0.05, max: 10.0 }),
            invert: Some("invert_y".into()),
            note: String::new(),
            actions: vec![action(jump, "Space", &[]), action(run, "Shift, Enter", if format == Format::Controls { &["a"] } else { &[] })],
        }
    }

    fn edit(k: &Keys, text: &[u8], c: Change) -> Result<Vec<u8>, String> {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("controls.ini");
        std::fs::write(&file, text).unwrap();
        change(k, &file, &c)?;
        let after = std::fs::read(&file).unwrap();
        if after != text {
            assert_eq!(std::fs::read(dir.path().join("controls.ini.original")).unwrap(), text, "copy before the first change");
        }
        Ok(after)
    }

    fn bind(action: &str, vk: u8) -> Change {
        Change::Bind { action: action.into(), vk }
    }

    #[test]
    fn only_the_edited_line_changes_and_encoding_and_line_ends_stay() {
        let k = keys(Format::Controls, None);
        // BOM, CRLF, um byte que não é UTF-8, comentário na linha e chave desconhecida.
        let text = b"\xEF\xBB\xBF; meu\xE7\r\njump   =  SPACE ; pular\r\nfoo = bar\r\nsprint=Shift\r\n";
        let got = edit(&k, text, bind("jump", b'G')).unwrap();
        assert_eq!(got, b"\xEF\xBB\xBF; meu\xE7\r\njump   =  G ; pular\r\nfoo = bar\r\nsprint=Shift\r\n");
        let got = edit(&k, b"sensitivity = 1.0\nsprint=Shift", Change::Sensitivity { value: 2.5 }).unwrap();
        assert_eq!(got, b"sensitivity = 2.5\nsprint=Shift");
        // Linha que falta entra no fim, ou antes da seção do controle.
        let got = edit(&k, b"sprint = Shift\n[pad]\njump = a\n", bind("jump", 6)).unwrap();
        assert_eq!(got, b"sprint = Shift\njump = Mouse5\n[pad]\njump = a\n");
        assert_eq!(edit(&k, b"sprint = Shift", Change::Invert { value: true }).unwrap(), b"sprint = Shift\r\ninvert_y = 1\r\n");
        let utf16: Vec<u8> = "\u{feff}jump = Space\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let want: Vec<u8> = "\u{feff}jump = F5\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(edit(&k, &utf16, bind("jump", 0x74)).unwrap(), want);
    }

    #[test]
    fn clearing_and_going_back_to_default_in_each_format() {
        let k = keys(Format::Controls, None);
        assert_eq!(edit(&k, b"jump = G\n", Change::Clear { action: "jump".into() }).unwrap(), b"jump = none\n");
        assert_eq!(edit(&k, b"a = G\n", Change::Default { action: "sprint".into() }).unwrap(), b"a = Shift, Enter\n", "an alias line is the one edited");
        assert_eq!(edit(&k, b"sensitivity = 2\n", Change::Default { action: "jump".into() }).unwrap(), b"sensitivity = 2\n");
        let d = keys(Format::Darner, None);
        let cleared = edit(&d, b"X = Space\nA = Shift\nA = Enter # b\n", Change::Clear { action: "A".into() }).unwrap();
        assert_eq!(cleared, b"X = Space\n#off A = Shift\n#off A = Enter # b\n");
        assert_eq!(edit(&d, &cleared, bind("A", b'K')).unwrap(), b"X = Space\nA = K\n#off A = Enter # b\n");
        // Sem nome no formato: vai em hexadecimal, que o port entende.
        assert_eq!(edit(&d, b"X = Space\n", bind("X", 0x74)).unwrap(), b"X = 0x74\n");
        assert_eq!(edit(&d, b"X = Q\nX = E\n", bind("X", b'R')).unwrap(), b"X = R\n#off X = E\n");
    }

    #[test]
    fn a_preset_profile_becomes_custom_only_when_every_key_is_listed() {
        let k = keys(Format::Controls, Some("classic"));
        let full = b"profile = classic\njump = Space\nsprint = Shift\n";
        assert_eq!(edit(&k, full, bind("jump", b'G')).unwrap(), b"profile = custom\njump = G\nsprint = Shift\n");
        assert!(edit(&k, b"profile = classic\njump = Space\n", bind("jump", b'G')).is_err());
        assert!(edit(&k, b"sensitivity = 1\n", bind("jump", b'G')).is_err(), "no profile line in a classic port");
        assert_eq!(edit(&k, b"profile = custom\n", bind("jump", b'G')).unwrap(), b"profile = custom\njump = G\n");
        let m = keys(Format::Controls, Some("modern"));
        assert!(edit(&m, b"sensitivity = 1\n", bind("jump", b'G')).is_ok());
    }

    #[test]
    fn what_we_do_not_understand_is_left_alone() {
        let k = keys(Format::Controls, None);
        for bad in [b"jump Space\n".as_slice(), b"jump = a\0\n", b"\xFF\xFEj"] {
            assert!(edit(&k, bad, bind("jump", b'G')).is_err());
        }
        assert!(edit(&k, b"jump = a\n", bind("jump", 0x1B)).is_err());
        assert!(edit(&k, b"jump = a\n", bind("nope", b'G')).is_err());
        let mut narrow = keys(Format::Controls, None);
        narrow.mouse = vec![4, 5, 6];
        assert!(edit(&narrow, b"jump = a\n", bind("jump", 1)).is_err());
        let dir = tempfile::tempdir().unwrap();
        assert!(change(&k, &dir.path().join("controls.ini"), &bind("jump", b'G')).is_err(), "never created");
        assert!(!dir.path().join("controls.ini").exists());
    }

    #[test]
    fn view_reads_keys_and_a_bad_manifest_entry_drops_only_the_field() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("controls.ini");
        std::fs::write(&file, "jump = SPACE, mouse4\ninvert_y = 1\n").unwrap();
        let v = view(&keys(Format::Controls, None), &file);
        assert_eq!(v.rows[0].keys, ["Space", "Mouse4"]);
        assert_eq!(v.rows[1].keys, ["Shift", "Enter"], "missing line: the port's default");
        assert_eq!((v.sensitivity_value, v.invert), (Some(1.0), Some(true)));

        let port = |keys: &str| {
            let json = format!(r#"{{"id":"a","name":"A","repo":"a/b","variants":{{}},"keys":{keys}}}"#);
            serde_json::from_str::<crate::manifest::Port>(&json).unwrap().keys
        };
        assert!(port(r#"{"format":"toml","paths":[],"actions":[]}"#).is_none());
        assert!(port("7").is_none());
        let good = port(r#"{"format":"controls","paths":["{portDir}\\controls.ini"],"actions":[{"id":"jump","label":"Pular","default":"Space"}]}"#).unwrap();
        assert!(good.valid(&[]));
        for bad in [r"C:\x\controls.ini", r"{portDir}\..\controls.ini", r"{portDir}\a.exe"] {
            let mut k = good.clone();
            k.paths = vec![bad.into()];
            assert!(!k.valid(&[]), "{bad}");
        }
    }
}
