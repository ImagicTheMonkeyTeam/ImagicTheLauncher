use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::portwatch::clean;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    pub join: String,
    pub players: u64,
    pub max_players: Option<u64>,
    pub version: Option<u64>,
    pub seen: Option<u64>,
    pub key: Option<String>,
    pub fingerprint: Option<String>,
    /// `fastermp`, `vimp`, `americasm` or `leonidamp`.
    pub platform: String,
    /// `join` is a page to open in the browser, not an address to copy.
    pub web: bool,
    /// `whitelist` or `password`; `None` is open or not said.
    pub access: Option<String>,
    pub languages: Vec<&'static str>,
    /// The id PortWatch gives the entry: it proves the key, which that list does not carry.
    #[serde(skip)]
    pub id: Option<String>,
}

const SIXM: &str = "fastermp";
const PLATFORMS: [&str; 4] = [SIXM, "vimp", "americasm", "leonidamp"];
const AMERICASM_PAGE: &str = "https://americasm.tech/join/";

/// PortWatch names each FasterMP entry after the server key.
fn portwatch_id(key: &str) -> String {
    let hash = Sha256::digest(format!("{SIXM}:{}", key.to_ascii_lowercase()));
    format!("fm-{}", hash.iter().take(6).map(|b| format!("{b:02x}")).collect::<String>())
}

impl Server {
    /// The entry belongs to this key: told by the list itself, or by the PortWatch id.
    fn has_key(&self, key: &str) -> bool {
        match &self.key {
            Some(k) => k.eq_ignore_ascii_case(key),
            None => self.id.as_deref() == Some(portwatch_id(key).as_str()),
        }
    }

    pub fn is(&self, key_or_fingerprint: &str) -> bool {
        self.has_key(key_or_fingerprint) || self.fingerprint.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(key_or_fingerprint))
    }
}

fn tags(v: &Value) -> Vec<String> {
    let list = v.get("tags").and_then(Value::as_array).into_iter().flatten();
    list.filter_map(Value::as_str).map(|t| clean(t, 30)).filter(|t| !t.is_empty()).take(8).collect()
}

/// The launcher's languages a server says it speaks: told by the list, by its tags or by its name.
fn languages(v: &Value, name: &str, tags: &[String]) -> Vec<&'static str> {
    let told: Vec<String> = v.get("langs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_ascii_lowercase).collect();
    let name = name.to_uppercase();
    const SIGNS: [(&str, &[&str], &[&str]); 3] = [
        ("pt", &["br", "pt-br", "brasil", "brazil"], &["[BR]", "[PT-BR]", "\u{1F1E7}\u{1F1F7}"]),
        ("en", &["en", "eng", "english"], &["[EN]", "[ENG]"]),
        ("es", &["es", "esp", "español", "espanol", "spanish", "latam"], &["[ES]", "[ESP]", "[LATAM]", "\u{1F1EA}\u{1F1F8}"]),
    ];
    let speaks = |(code, words, marks): &(&str, &[&str], &[&str])| {
        told.iter().any(|l| l == code || l.starts_with(&format!("{code}-"))) || tags.iter().any(|t| words.contains(&t.to_lowercase().as_str())) || marks.iter().any(|m| name.contains(m))
    };
    SIGNS.iter().filter(|s| speaks(s)).map(|s| s.0).collect()
}

fn by_players(mut servers: Vec<Server>) -> Vec<Server> {
    servers.sort_by(|a, b| b.players.cmp(&a.players).then_with(|| a.name.cmp(&b.name)));
    servers
}

fn num(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(Value::as_f64).filter(|n| n.is_finite() && *n >= 0.0).map(|n| n as u64)
}

fn text(v: &Value, key: &str, max: usize) -> String {
    clean(v.get(key).and_then(Value::as_str).unwrap_or(""), max)
}

// Player names are never kept: the list only needs how many are online.
fn parse_server(v: &Value) -> Option<Server> {
    let name = text(v, "name", 80);
    let join = Some(text(v, "join", 120))
        .filter(|j| !j.is_empty())
        .or_else(|| Some(format!("{}:{}", text(v, "address", 100), num(v, "port")?)))
        .filter(|j| !j.starts_with(':') && !j.contains(char::is_whitespace))?;
    (!name.is_empty()).then_some(())?;
    let players = v
        .get("players")
        .and_then(Value::as_array)
        .map(|p| p.len() as u64)
        .or_else(|| num(v, "player_count"))
        .or_else(|| num(v, "players"))
        .unwrap_or(0);
    let tags = tags(v);
    Some(Server {
        languages: languages(v, &name, &tags),
        platform: SIXM.into(),
        web: false,
        access: None,
        id: None,
        name,
        description: text(v, "description", 300),
        tags,
        join,
        players,
        max_players: num(v, "max_players").filter(|m| *m > 0),
        version: num(v, "version"),
        seen: num(v, "seen"),
        key: Some(text(v, "key", 128)).filter(|k| !k.is_empty()),
        fingerprint: Some(text(v, "fingerprint", 128)).filter(|k| !k.is_empty()),
    })
}

pub fn parse(bytes: &[u8]) -> Option<Vec<Server>> {
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let list = root.as_object()?.get("servers")?.as_array()?;
    Some(by_players(list.iter().filter_map(parse_server).collect()))
}

// An entry with no way in (no address and no page we know) is left out.
fn parse_live_server(v: &Value) -> Option<Server> {
    let platform = PLATFORMS.into_iter().find(|p| v.get("p").and_then(Value::as_str) == Some(p))?;
    let name = text(v, "name", 80);
    (!name.is_empty()).then_some(())?;
    let link = text(v, "join", 300);
    let addr = text(v, "addr", 120);
    let page = link.strip_prefix(AMERICASM_PAGE).is_some_and(|c| !c.is_empty() && c.chars().all(|c| c.is_ascii_alphanumeric()));
    let (join, web) = match platform {
        "americasm" if page => (link.clone(), true),
        _ => (addr, false),
    };
    (web || join.contains(':') && !join.starts_with(':') && !join.contains(char::is_whitespace)).then_some(())?;
    // "mod sixm join <address> <fingerprint>"; the address must be the one shown.
    let fingerprint = link.strip_prefix("mod sixm join ").and_then(|r| r.strip_prefix(&join)).map(str::trim).filter(|f| !f.is_empty() && f.chars().all(|c| c.is_ascii_hexdigit()));
    let tags = tags(v);
    Some(Server {
        languages: languages(v, &name, &tags),
        platform: platform.into(),
        web,
        access: Some(text(v, "access", 20)).filter(|a| a == "whitelist" || a == "password"),
        id: Some(text(v, "id", 40)).filter(|i| !i.is_empty()),
        description: text(v, "desc", 300),
        players: num(v, "n").unwrap_or(0),
        max_players: num(v, "max").filter(|m| *m > 0),
        version: None,
        seen: None,
        key: None,
        fingerprint: fingerprint.map(String::from),
        name,
        tags,
        join,
    })
}

/// PortWatch's list of every multiplayer platform.
pub fn parse_live(bytes: &[u8]) -> Option<Vec<Server>> {
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let list = root.as_object()?.get("servers")?.as_array()?;
    Some(by_players(list.iter().filter_map(parse_live_server).collect()))
}

/// A server pinned at the top of the page, from the manifest (so a highlight can be sold or
/// removed without a new launcher version). Players and description come from the live list.
/// The list is self-declared by each server, so the pin needs key, fingerprint AND address to match:
/// a copy of the fingerprint pointing elsewhere never gets the badge.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Featured {
    pub key: String,
    pub fingerprint: String,
    pub join: String,
    pub name: String,
    #[serde(default)]
    pub discord: Option<String>,
    #[serde(default)]
    pub sponsored: bool,
}

impl Featured {
    pub fn valid(&self) -> bool {
        let hex = |k: &str| (16..=128).contains(&k.len()) && k.chars().all(|c| c.is_ascii_hexdigit());
        hex(&self.key)
            && hex(&self.fingerprint)
            && !self.join.is_empty()
            && self.join.len() <= 120
            && !self.join.contains(char::is_whitespace)
            && self.join.contains(':')
            && !self.name.trim().is_empty()
            && self.discord.as_deref().is_none_or(|d| d.starts_with("https://discord.gg/") || d.starts_with("https://discord.com/invite/"))
    }

    fn matches(&self, s: &Server) -> bool {
        let same = |a: &str, b: Option<&str>| b.is_some_and(|b| a.eq_ignore_ascii_case(b));
        s.has_key(&self.key) && same(&self.fingerprint, s.fingerprint.as_deref()) && same(&self.join, Some(&s.join))
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Pinned {
    pub name: String,
    pub discord: Option<String>,
    pub sponsored: bool,
    /// `None`: not in the live list now, or not trusted ("Offline agora", no address to copy).
    pub server: Option<Server>,
}

/// Takes the featured servers out of the list (they are not repeated below) and pairs each with its
/// live entry. Fails safe: no match, or more than one, leaves the card offline. Returns what to log.
pub fn pin(mut servers: Vec<Server>, featured: &[Featured]) -> (Vec<Pinned>, Vec<Server>, Vec<String>) {
    let mut log = Vec::new();
    let pinned = featured
        .iter()
        .map(|f| {
            let hits: Vec<usize> = servers.iter().enumerate().filter(|(_, s)| f.matches(s)).map(|(i, _)| i).collect();
            let lookalikes = servers.iter().filter(|s| s.fingerprint.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&f.fingerprint)) && !f.matches(s)).count();
            if lookalikes > 0 {
                log.push(format!("{}: {lookalikes} entrada(s) com o mesmo fingerprint e outra chave ou outro endereço; ignoradas", f.name));
            }
            let server = match hits.as_slice() {
                [one] => Some(servers.remove(*one)),
                [] => None,
                many => {
                    log.push(format!("{}: {} entradas iguais na lista; nenhuma fixada", f.name, many.len()));
                    None
                }
            };
            Pinned { name: f.name.clone(), discord: f.discord.clone(), sponsored: f.sponsored, server }
        })
        .collect();
    (pinned, servers, log)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/servers.json");

    #[test]
    fn parses_saved_fixture() {
        let list = parse(FIXTURE).expect("fixture parses");
        assert!(list.len() > 50, "{}", list.len());
        assert!(list.windows(2).all(|w| w[0].players >= w[1].players));
        assert!(list.iter().all(|s| !s.join.is_empty() && s.tags.len() <= 8));
        assert!(list[0].players > 0 && list[0].max_players.is_some());
    }

    fn live(name: &str, rest: &str) -> String {
        format!(r#"{{"id":"x","p":"fastermp","name":"{name}","n":1,"max":9,{rest}}}"#)
    }

    #[test]
    fn parses_every_platform() {
        let raw = format!(
            r#"{{"platforms":[],"servers":[{},
            {{"id":"vi-1","p":"vimp","name":"Drogas","n":19,"max":64,"addr":"35.2.3.4:7788","join":"vimp://connect/35.2.3.4:7788","access":"password"}},
            {{"id":"am-1","p":"americasm","name":"UL","n":8,"max":128,"join":"https://americasm.tech/join/wpufwfrs","access":"whitelist"}},
            {{"id":"am-2","p":"americasm","name":"Isca","n":8,"max":1,"join":"https://americasm.tech/join/../x?y"}},
            {{"id":"am-3","p":"americasm","name":"Isca 2","n":8,"max":1,"join":"https://evil.example/join/abc"}},
            {{"id":"lm-1","p":"leonidamp","name":"A7","n":0,"max":2048,"addr":"31.9.7.1:49251"}},
            {{"id":"zz-1","p":"outra","name":"Nova","n":5,"addr":"1.1.1.1:1"}},
            {}]}}"#,
            live("[BR] Cidade", r#""addr":"h.example:30120","join":"mod sixm join h.example:30120 ab12","access":"open""#),
            live("Sem entrada", r#""langs":["en"]"#),
        );
        let list = parse_live(raw.as_bytes()).unwrap();
        assert_eq!(list.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Drogas", "UL", "[BR] Cidade", "A7"]);
        assert_eq!((list[0].join.as_str(), list[0].web, list[0].access.as_deref()), ("35.2.3.4:7788", false, Some("password")));
        assert_eq!((list[1].web, list[1].access.as_deref()), (true, Some("whitelist")));
        assert_eq!((list[2].fingerprint.as_deref(), list[2].access.as_deref(), &list[2].languages), (Some("ab12"), None, &vec!["pt"]));
        assert!(list[0].languages.is_empty() && list[3].fingerprint.is_none());
        assert!(parse_live(b"[]").is_none());
    }

    #[test]
    fn the_portwatch_list_still_needs_the_key_to_pin() {
        let f = sixbr();
        let entry = |id: &str, fp: &str, addr: &str| {
            let raw = format!(r#"{{"servers":[{{"id":"{id}","p":"fastermp","name":"X","n":1,"max":9,"addr":"{addr}","join":"mod sixm join {addr} {fp}"}}]}}"#);
            parse_live(raw.as_bytes()).unwrap()
        };
        let real = entry("fm-d6acc5ce519b", &f.fingerprint, &f.join);
        assert!(pin(real.clone(), std::slice::from_ref(&f)).0[0].server.is_some());
        assert!(real[0].is(&f.key) && real[0].is(&f.fingerprint) && !real[0].is("ab"));
        for fake in [entry("fm-000000000000", &f.fingerprint, &f.join), entry("fm-d6acc5ce519b", "ab12", &f.join), entry("fm-d6acc5ce519b", &f.fingerprint, "6.6.6.6:30120")] {
            assert_eq!(pin(fake, std::slice::from_ref(&f)).0[0].server, None);
        }
    }

    #[test]
    fn rejects_wrong_shape_and_bad_entries() {
        assert!(parse(b"[]").is_none());
        assert!(parse(br#"{"servers":{}}"#).is_none());
        let raw = br#"{"servers":[
            {"name":"A\u0007 b","address":"h.example","port":30120,"player_count":4,"max_players":0,"tags":["rp",1,""]},
            {"name":"B","join":"b.example:1","players":["x","y"],"max_players":32},
            {"name":"","join":"c:1"},
            {"name":"D","address":"","port":1},
            {"name":"E","join":"bad host:1"}]}"#;
        let list = parse(raw).unwrap();
        assert_eq!(list.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["A b", "B"]);
        assert_eq!((list[0].join.as_str(), list[0].players, list[0].max_players), ("h.example:30120", 4, None));
        assert_eq!(list[0].tags, ["rp"]);
        assert_eq!((list[1].players, list[1].max_players), (2, Some(32)));
    }

    fn sixbr() -> Featured {
        Featured {
            key: "EA06FC99E57622A7D0A863E4FE444107286FD39F3FBB57618289100EC7112574".into(),
            fingerprint: "7fc198eb6efdb78232bf8aada1817438d10ee15d5c9262450228de8e06a43df2".into(),
            join: "189.11.188.182:30120".into(),
            name: "SixBR".into(),
            discord: Some("https://discord.gg/wVWdybWn6d".into()),
            sponsored: false,
        }
    }

    #[test]
    fn featured_needs_key_fingerprint_and_address() {
        let list = parse(FIXTURE).unwrap();
        let total = list.len();
        let gone = Featured { key: "ab".repeat(32), name: "Fora".into(), sponsored: true, ..sixbr() };
        let (pinned, rest, log) = pin(list.clone(), &[sixbr(), gone]);
        assert!(pinned[0].server.as_ref().unwrap().name.contains("SIXBR"), "valid: key, fingerprint and address match");
        assert_eq!(pinned[1].server, None, "not in the live list: offline card");
        assert_eq!(rest.len(), total - 1, "the pinned server is not repeated below");
        assert!(log.is_empty());

        let real = pinned[0].server.clone().unwrap();
        let impostor = Server { key: Some("cd".repeat(32)), join: "6.6.6.6:30120".into(), ..real.clone() };
        let (pinned, rest, log) = pin(vec![impostor.clone()], &[sixbr()]);
        assert_eq!(pinned[0].server, None, "same fingerprint, other key and address: not pinned");
        assert_eq!(rest.len(), 1);
        assert_eq!(log.len(), 1);
        let moved = Server { join: "6.6.6.6:30120".into(), ..real.clone() };
        assert_eq!(pin(vec![moved], &[sixbr()]).0[0].server, None, "same key and fingerprint, other address: not pinned");

        let (pinned, rest, log) = pin(vec![real.clone(), real], &[sixbr()]);
        assert_eq!(pinned[0].server, None, "two identical entries: none is pinned");
        assert_eq!(rest.len(), 2);
        assert!(log[0].contains("2 entradas"));

        assert!(sixbr().valid());
        assert!(!Featured { discord: Some("https://evil.example".into()), ..sixbr() }.valid());
        assert!(!Featured { key: "../x".into(), ..sixbr() }.valid());
        assert!(!Featured { join: "bad host:1".into(), ..sixbr() }.valid());
    }

    #[tokio::test]
    #[ignore = "rede: lê a lista de verdade do PortWatch"]
    async fn live_list_has_every_platform_and_our_server() {
        let client = crate::cache::client(std::time::Duration::from_secs(20), true);
        let body = client.get(crate::config::SERVERS_LIVE_URL).send().await.unwrap().bytes().await.unwrap();
        let list = parse_live(&body).unwrap();
        for p in PLATFORMS {
            println!("{p}: {}", list.iter().filter(|s| s.platform == p).count());
        }
        println!("em português: {}", list.iter().filter(|s| s.languages.contains(&"pt")).count());
        assert!(list.len() > 50);
        assert!(pin(list, &[sixbr()]).0[0].server.is_some());
    }

    #[tokio::test]
    async fn cached_list_survives_offline() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let url = format!("{}/api/servers", server.url());
        let client = crate::cache::client(std::time::Duration::from_secs(5), true);
        let ok = server.mock("GET", "/api/servers").with_body(r#"{"servers":[{"name":"S","join":"s:1"}]}"#).create_async().await;
        let got = crate::cache::fetch(&client, dir.path(), &url, 0, true, 1 << 20, |b| parse(b).is_some()).await.ok().unwrap();
        assert_eq!(parse(&got.body).unwrap()[0].join, "s:1");
        ok.remove_async().await;
        server.mock("GET", "/api/servers").with_status(503).create_async().await;
        let got = crate::cache::fetch(&client, dir.path(), &url, 0, true, 1 << 20, |b| parse(b).is_some()).await.ok().unwrap();
        assert!(got.stale);
        assert_eq!(parse(&got.body).unwrap().len(), 1);
    }
}
