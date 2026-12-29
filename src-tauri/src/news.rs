use serde::{Deserialize, Serialize};

use crate::config;
use crate::i18n::Lang;
use crate::portwatch::clean;

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct News {
    pub next: Vec<String>,
    pub items: Vec<NewsItem>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct NewsItem {
    pub id: String,
    pub date: String,
    pub title: String,
    pub text: String,
    pub link: Option<String>,
    pub port: Option<String>,
    /// Optional title and text in English and Spanish; the screen gets them already in place.
    #[serde(skip_serializing)]
    pub en: Option<Words>,
    #[serde(skip_serializing)]
    pub es: Option<Words>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Words {
    pub title: String,
    pub text: String,
}

impl News {
    /// Puts each item in `lang`; what has no translation stays in Portuguese.
    pub fn localize(&mut self, lang: Lang) {
        for item in &mut self.items {
            let words = match lang {
                Lang::Pt => None,
                Lang::En => item.en.take(),
                Lang::Es => item.es.take(),
            };
            let Some(words) = words else { continue };
            if !words.title.is_empty() {
                item.title = words.title;
            }
            if !words.text.is_empty() {
                item.text = words.text;
            }
        }
    }
}

pub fn safe_link(link: &str) -> bool {
    link.starts_with("https://") && link.len() < 500 && !link.contains(char::is_whitespace)
}

/// Grows with every published change (`aaaammddNN`, like the manifest's).
pub fn revision(bytes: &[u8]) -> u64 {
    serde_json::from_slice::<serde_json::Value>(bytes).ok().and_then(|v| v.get("revision")?.as_u64()).unwrap_or(0)
}

fn body(text: &str) -> String {
    text.chars().filter(|c| *c == '\n' || !c.is_control()).take(4000).collect()
}

pub fn parse(bytes: &[u8]) -> Option<News> {
    #[derive(Deserialize)]
    struct Raw {
        version: u32,
        #[serde(flatten)]
        news: News,
    }
    let raw: Raw = serde_json::from_slice(bytes).ok()?;
    (raw.version == 1).then_some(())?;
    let mut news = raw.news;
    news.next = news.next.iter().map(|n| clean(n, 300)).filter(|n| !n.is_empty()).take(20).collect();
    news.items.retain(|i| !i.id.is_empty() && !i.title.is_empty());
    for item in &mut news.items {
        item.title = clean(&item.title, 120);
        item.text = body(&item.text);
        for words in [&mut item.en, &mut item.es].into_iter().flatten() {
            words.title = clean(&words.title, 120);
            words.text = body(&words.text);
        }
        item.date = clean(&item.date, 10);
        item.link = item.link.take().filter(|l| safe_link(l));
    }
    news.items.sort_by(|a, b| b.date.cmp(&a.date));
    Some(news)
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Change {
    pub tag: Option<String>,
    pub text: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Section {
    pub version: String,
    pub date: String,
    pub items: Vec<Change>,
}

pub fn changelog(md: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut comment = false;
    let mut skip = false;
    for line in md.lines().map(str::trim) {
        if comment || line.starts_with("<!--") {
            comment = !line.contains("-->");
            continue;
        }
        if let Some(head) = line.strip_prefix("## ") {
            let mut parts = head.splitn(2, '·').map(str::trim);
            let version = parts.next().unwrap_or("").trim_start_matches(['v', 'V']).to_string();
            skip = !version.starts_with(|c: char| c.is_ascii_digit());
            if !skip {
                sections.push(Section { version, date: parts.next().unwrap_or("").into(), items: vec![] });
            }
            continue;
        }
        let (Some(item), false, Some(section)) = (line.strip_prefix("- "), skip, sections.last_mut()) else { continue };
        let first = item.split_whitespace().next().unwrap_or("").trim_end_matches(':');
        let tag = ["NOVO", "CORRIGIDO", "MELHOROU"].into_iter().find(|t| first.eq_ignore_ascii_case(t));
        let text = match tag {
            Some(_) => item[item.find(char::is_whitespace).unwrap_or(item.len())..].trim().to_string(),
            None => item.to_string(),
        };
        section.items.push(Change { tag: tag.map(String::from), text });
    }
    sections
}

/// The launcher's own change list: each version in the language asked for, or in Portuguese when it
/// has not been translated.
pub fn changelog_in(lang: Lang) -> Vec<Section> {
    let mut sections = changelog(config::CHANGELOG);
    let translated = match lang {
        Lang::Pt => return sections,
        Lang::En => changelog(config::CHANGELOG_EN),
        Lang::Es => changelog(config::CHANGELOG_ES),
    };
    for section in &mut sections {
        if let Some(there) = translated.iter().find(|s| s.version == section.version) {
            section.items = there.items.clone();
        }
    }
    sections
}

pub fn newer(a: &str, b: &str) -> bool {
    let nums = |s: &str| s.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (mut x, mut y) = (nums(a), nums(b));
    let n = x.len().max(y.len());
    x.resize(n, 0);
    y.resize(n, 0);
    x > y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changelog_sections_and_tags() {
        let md = "# Novidades\n## Próxima versão\n- NOVO: futuro\n<!-- oculto\n- NOVO: x\n-->\n## v0.2.0 · 20/12/2026\n- CORRIGIDO: **erro** ao instalar\n- texto livre\n## v0.1.0 · 18/12/2026\n- NOVO primeira\n";
        let s = changelog(md);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].version, "0.2.0");
        assert_eq!(s[0].date, "20/12/2026");
        assert_eq!(s[0].items[0], Change { tag: Some("CORRIGIDO".into()), text: "**erro** ao instalar".into() });
        assert_eq!(s[0].items[1].tag, None);
        assert_eq!(s[1].items[0].text, "primeira");
        assert!(!changelog(crate::config::CHANGELOG).is_empty());
    }

    #[test]
    fn news_feed_is_sanitized() {
        let raw = br#"{"version":1,"next":["a"],"items":[
            {"id":"1","date":"2026-12-01","title":"Velha","text":"t","link":"javascript:alert(1)"},
            {"id":"2","date":"2026-12-18","title":"Nova","text":"t","link":"https://portwatch-vi.xyz/"},
            {"id":"","title":"sem id"}]}"#;
        let n = parse(raw).unwrap();
        assert_eq!(n.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["2", "1"]);
        assert_eq!(n.items[1].link, None);
        assert!(parse(crate::config::EMBEDDED_NEWS.as_bytes()).is_some());
        assert!(parse(br#"{"version":9}"#).is_none());
    }

    #[test]
    fn each_language_gets_its_words_and_falls_back_to_portuguese() {
        let raw = br#"{"version":1,"items":[{"id":"1","date":"d","title":"Oi","text":"t","en":{"title":"Hi"}}]}"#;
        let in_lang = |l| {
            let mut n = parse(raw).unwrap();
            n.localize(l);
            (n.items[0].title.clone(), n.items[0].text.clone())
        };
        assert_eq!(in_lang(Lang::Pt), ("Oi".into(), "t".into()));
        assert_eq!(in_lang(Lang::En), ("Hi".into(), "t".into()));
        assert_eq!(in_lang(Lang::Es), ("Oi".into(), "t".into()));
        let pt = changelog_in(Lang::Pt);
        for l in [Lang::En, Lang::Es] {
            let there = changelog_in(l);
            assert_eq!(there.len(), pt.len());
            for version in ["0.5.0", "0.4.0"] {
                let [a, b] = [&pt, &there].map(|s| s.iter().find(|s| s.version == version).unwrap());
                assert!(a.items != b.items, "{l:?} {version} translated");
                assert_eq!(a.items.iter().map(|i| &i.tag).collect::<Vec<_>>(), b.items.iter().map(|i| &i.tag).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn version_order() {
        assert!(newer("0.2.0", "0.1.9"));
        assert!(newer("1.0", "0.9.9"));
        assert!(!newer("1.0", "1.0.0"));
    }
}
