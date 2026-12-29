use serde::Serialize;
use serde_json::Value;

use crate::news::safe_link;
use crate::portwatch::clean;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Link {
    pub label: String,
    pub url: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Takedown {
    pub date: Option<String>,
    pub url: Option<String>,
    pub code: Option<u64>,
    pub dmca: bool,
    pub last_score: Option<f64>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    pub name: String,
    #[serde(skip)]
    pub repo: String,
    #[serde(skip)]
    pub lab: Option<String>,
    pub summary: String,
    pub highlights: Vec<String>,
    pub blockers: Vec<String>,
    pub gpu: Vec<String>,
    pub based_on: Vec<String>,
    pub proof: Option<Link>,
    pub takedown: Option<Takedown>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Story {
    pub id: String,
    pub date: String,
    pub category: String,
    pub title: String,
    pub dek: String,
    pub link: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Tracker {
    pub updated: String,
    pub cards: Vec<Card>,
    pub news: Vec<Story>,
}

const SITE: &str = "https://portwatch-vi.xyz";

fn text(v: &Value, key: &str, max: usize) -> String {
    clean(v.get(key).and_then(Value::as_str).unwrap_or(""), max)
}

fn list(v: &Value, key: &str, max: usize, each: usize) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|s| clean(s, each))
        .filter(|s| !s.is_empty())
        .take(max)
        .collect()
}

fn link(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(|u| clean(u, 400)).filter(|u| safe_link(u))
}

fn day(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(|d| clean(d, 10)).filter(|d| !d.is_empty())
}

fn effort(e: &Value) -> Option<Card> {
    let id = text(e, "id", 80);
    (!id.is_empty()).then_some(())?;
    let stats = e.get("stats");
    let code = stats.and_then(|s| s.get("missingStatus")).and_then(Value::as_u64);
    let notice = stats.and_then(|s| s.get("dmca"));
    let takedown = (code.is_some() || notice.is_some_and(Value::is_object)).then(|| Takedown {
        date: day(notice.and_then(|n| n.get("date"))),
        url: link(notice.and_then(|n| n.get("url"))),
        dmca: code == Some(451) || notice.is_some_and(Value::is_object),
        code,
        last_score: None,
    });
    let proof = e.get("proof").and_then(|p| {
        Some(Link { label: clean(p.get("label")?.as_str()?, 120), url: link(p.get("url"))? })
    });
    Some(Card {
        name: Some(text(e, "name", 60)).filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone()),
        id,
        repo: text(e, "repo", 120),
        lab: None,
        summary: text(e, "summary", 600),
        highlights: list(e, "highlights", 5, 300),
        blockers: list(e, "blockers", 5, 300),
        gpu: list(e, "gpu", 4, 20),
        based_on: list(e, "basedOn", 6, 80),
        proof,
        takedown,
    })
}

fn same(a: &str, b: &str) -> bool {
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

// PortWatch "nukedBuilds": builds taken down, with the date and the last score they had.
fn nuke(cards: &mut Vec<Card>, n: &Value) {
    let (lab, effort, repo) = (text(n, "lab", 80), text(n, "effort", 80), text(n, "repo", 120));
    let takedown = Takedown {
        date: day(n.get("at")),
        url: link(n.get("url")),
        code: None,
        dmca: n.get("cause").and_then(Value::as_str) == Some("dmca"),
        last_score: n.get("last").and_then(|l| l.get("score")).and_then(Value::as_f64).filter(|s| s.is_finite()),
    };
    let found = cards.iter_mut().find(|c| same(&effort, &c.id) || same(&repo, &c.repo));
    match found {
        Some(card) => {
            card.lab = card.lab.take().or(Some(lab).filter(|l| !l.is_empty()));
            let old = card.takedown.take();
            card.takedown = Some(Takedown {
                code: old.as_ref().and_then(|o| o.code),
                dmca: takedown.dmca || old.as_ref().is_some_and(|o| o.dmca),
                ..takedown
            });
        }
        None if !lab.is_empty() => cards.push(Card {
            id: lab.clone(),
            name: Some(text(n, "name", 60)).filter(|n| !n.is_empty()).unwrap_or_else(|| lab.clone()),
            repo,
            lab: Some(lab),
            summary: String::new(),
            highlights: vec![],
            blockers: vec![],
            gpu: vec![],
            based_on: vec![],
            proof: None,
            takedown: Some(takedown),
        }),
        None => {}
    }
}

fn story(n: &Value) -> Option<Story> {
    let id = text(n, "id", 120);
    let title = text(n, "title", 200);
    let safe_id = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    (safe_id && !title.is_empty()).then_some(())?;
    // Rule 6: title, one-line summary, date, category and a link to PortWatch; never the body or image.
    Some(Story {
        link: format!("{SITE}/news/{id}"),
        id,
        date: text(n, "date", 10),
        category: text(n, "category", 30),
        title,
        dek: text(n, "dek", 400),
    })
}

pub fn parse(bytes: &[u8]) -> Option<Tracker> {
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let efforts = root.as_object()?.get("efforts")?.as_array()?;
    let mut cards: Vec<Card> = efforts.iter().filter_map(effort).collect();
    let names: Vec<(String, String)> = cards.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
    for card in &mut cards {
        for parent in &mut card.based_on {
            if let Some((_, name)) = names.iter().find(|(id, _)| id == parent) {
                *parent = name.clone();
            }
        }
    }
    for n in root.get("nukedBuilds").and_then(Value::as_array).into_iter().flatten() {
        nuke(&mut cards, n);
    }
    let mut news: Vec<Story> = root.get("news").and_then(Value::as_array).into_iter().flatten().filter_map(story).collect();
    news.sort_by(|a, b| b.date.cmp(&a.date));
    news.truncate(40);
    Some(Tracker { updated: text(&root, "updated", 40), cards, news })
}

impl Tracker {
    /// PortWatch effort ids rarely match the ranking ids, so the repo is the main key.
    pub fn card(&self, id: &str, repo: &str) -> Option<Card> {
        self.cards
            .iter()
            .find(|c| same(&c.repo, repo))
            .or_else(|| self.cards.iter().find(|c| same(&c.id, id) || c.lab.as_deref().is_some_and(|l| same(l, id))))
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/tracker.json");

    #[test]
    fn parses_saved_fixture() {
        let t = parse(FIXTURE).expect("fixture parses");
        assert!(t.cards.len() >= 77 && !t.updated.is_empty());
        let k = t.card("kelvaroq", "FABLINOO/Kelvaroq").unwrap();
        assert_eq!(k.based_on, ["VIctory", "hyphennn"]);
        assert_eq!(k.gpu, ["NVIDIA"]);
        assert_eq!((k.highlights.len(), k.blockers.len()), (3, 3));
        assert!(k.summary.starts_with("Kelvaroq is"));
        assert!(k.proof.as_ref().unwrap().url.starts_with("https://github.com/fablinoo/kelvaroq"));
        let td = k.takedown.unwrap();
        assert_eq!((td.code, td.dmca, td.date.as_deref()), (Some(451), true, Some("2026-12-15")));
        let v = t.card("victory-nvidia", "trustno1-coder/VIctory-NVIDIA").unwrap().takedown.unwrap();
        assert_eq!((v.date.as_deref(), v.last_score, v.code), (Some("2026-12-01"), Some(60.6), Some(451)));
        let nuked_only = t.card("razda4a-xen", "crossducking/RAZDA4A-XEN").unwrap();
        assert!(nuked_only.summary.is_empty() && nuked_only.takedown.unwrap().dmca);
        assert_eq!(t.card("victoryx", "VictoryX-dev/Revive").unwrap().id, "victoryx");
        assert!(t.card("vodka", "skuza-oss/vodka").is_none());
        assert_eq!(t.news.len(), 30);
        assert!(t.news.windows(2).all(|w| w[0].date >= w[1].date));
        assert!(t.news.iter().all(|n| n.link.starts_with("https://portwatch-vi.xyz/news/") && !n.title.is_empty()));
    }

    #[test]
    fn rejects_wrong_shape_and_unsafe_text() {
        assert!(parse(b"[]").is_none());
        assert!(parse(br#"{"efforts":{}}"#).is_none());
        let raw = br#"{"efforts":[
            {"id":"a","name":"A\u0007x","repo":"o/a","proof":{"label":"p","url":"javascript:alert(1)"},
             "highlights":["h1","",3],"stats":{"missingStatus":404}},
            {"name":"sem id"}],
          "nukedBuilds":[{"effort":"a","at":"2026-12-01","cause":"tos","url":"http://x"},{"repo":"z/z"}],
          "news":[{"id":"../x","title":"t"},{"id":"ok-1","title":"T","dek":"d","date":"2026-12-02","body":["no"]}]}"#;
        let t = parse(raw).unwrap();
        assert_eq!(t.cards.len(), 1);
        let a = &t.cards[0];
        assert_eq!((a.name.as_str(), a.proof.clone(), a.highlights.clone()), ("A x", None, vec!["h1".to_string()]));
        let td = a.takedown.clone().unwrap();
        assert_eq!((td.code, td.dmca, td.url, td.date.as_deref()), (Some(404), false, None, Some("2026-12-01")));
        assert_eq!(t.news.len(), 1);
        assert_eq!(t.news[0].link, "https://portwatch-vi.xyz/news/ok-1");
    }
}
