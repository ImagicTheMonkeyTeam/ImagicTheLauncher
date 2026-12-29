//! What is different now from the last session of a port that ended well. Facts only: "changed",
//! never "the cause".

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::sessions::Session;

/// Shorter than this is "closed in seconds": the game did not get far enough to count as working.
pub const GOOD_SECONDS: u64 = 120;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModState {
    pub tag: String,
    pub on: bool,
}

/// The mods the launcher installed and the launch options a session started with (the version is the
/// session's `tag`).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Setup {
    pub mods: BTreeMap<String, ModState>,
    pub options: BTreeMap<String, String>,
}

/// Exit code 0, not closed with "Encerrar", and long enough.
pub fn good(s: &Session) -> bool {
    !s.crashed && !s.stopped && s.code == Some(0) && s.seconds >= GOOD_SECONDS && s.setup.is_some()
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Change {
    Version { from: String, to: String },
    /// `what`: "added", "on", "updated", "off" or "removed".
    Mod { id: String, what: &'static str, from: String, to: String, on: bool },
    Option { key: String, from: std::option::Option<String>, to: std::option::Option<String> },
}

fn changes(good: &Session, tag: &str, now: &Setup) -> Vec<Change> {
    let Some(before) = &good.setup else { return vec![] };
    let mut out = vec![];
    if good.tag != tag {
        out.push(Change::Version { from: good.tag.clone(), to: tag.into() });
    }
    let ids: std::collections::BTreeSet<&String> = before.mods.keys().chain(now.mods.keys()).collect();
    for id in ids {
        let (was, is) = (before.mods.get(id), now.mods.get(id));
        let (was_on, is_on) = (was.is_some_and(|m| m.on), is.is_some_and(|m| m.on));
        let updated = matches!((was, is), (Some(a), Some(b)) if a.tag != b.tag);
        let what = match (was_on, is_on) {
            (false, false) => continue,
            (false, true) if was.is_none() => "added",
            (false, true) => "on",
            (true, true) if updated => "updated",
            (true, true) => continue,
            (true, false) if is.is_none() => "removed",
            (true, false) if updated => "updated",
            (true, false) => "off",
        };
        let text = |m: std::option::Option<&ModState>| m.map(|m| m.tag.clone()).unwrap_or_default();
        out.push(Change::Mod { id: id.clone(), what, from: text(was), to: text(is), on: is_on });
    }
    let keys: std::collections::BTreeSet<&String> = before.options.keys().chain(now.options.keys()).collect();
    for key in keys {
        let (from, to) = (before.options.get(key), now.options.get(key));
        if from != to {
            out.push(Change::Option { key: key.clone(), from: from.cloned(), to: to.cloned() });
        }
    }
    out
}

/// The changes since the last good session of `port`, and whether to offer "play without mods": two
/// crashes in a row, both with exactly what is there now, nothing changed, and there are mods.
pub fn compare(all: &[Session], port: &str, tag: &str, now: &Setup, has_mods: bool) -> (Vec<Change>, bool) {
    let mine: Vec<&Session> = all.iter().filter(|s| s.port == port).collect();
    let found = mine.iter().rev().find(|s| good(s)).map(|g| changes(g, tag, now)).unwrap_or_default();
    let same = |s: &&&Session| s.crashed && !s.no_mods && s.tag == tag && s.setup.as_ref() == Some(now);
    let twice = mine.iter().rev().take(2).filter(same).count() == 2;
    let offer = found.is_empty() && has_mods && twice;
    (found, offer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(mods: &[(&str, &str, bool)], options: &[(&str, &str)]) -> Setup {
        Setup {
            mods: mods.iter().map(|(id, tag, on)| (id.to_string(), ModState { tag: tag.to_string(), on: *on })).collect(),
            options: options.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        }
    }

    fn session(tag: &str, seconds: u64, code: std::option::Option<i32>, setup: Setup) -> Session {
        Session { port: "p".into(), tag: tag.into(), start: 0, seconds, code, stopped: false, crashed: crate::sessions::crashed(code, false), fps: None, no_mods: false, setup: Some(setup), vram_mb: None, ram_mb: None }
    }

    #[test]
    fn what_counts_as_a_good_session() {
        let s = |seconds, code| session("v1", seconds, code, Setup::default());
        assert!(good(&s(600, Some(0))));
        assert!(!good(&s(20, Some(0))), "closed in seconds");
        assert!(!good(&s(600, Some(1))));
        assert!(!good(&s(600, None)), "unknown end is not proof it worked");
        assert!(!good(&Session { stopped: true, ..s(600, Some(0)) }), "closed with Encerrar (usually frozen)");
        assert!(!good(&Session { setup: None, ..s(600, Some(0)) }), "sessions from before have nothing to compare");
    }

    #[test]
    fn lists_only_what_changed_since_it_last_worked() {
        let before = setup(&[("a", "1", true), ("b", "1", false), ("d", "1", true), ("e", "1", true)], &[("fps", "30")]);
        let now = setup(&[("a", "2", true), ("b", "1", true), ("c", "1", true), ("d", "1", false), ("off", "1", false)], &[("fps", "60"), ("hdr", "1")]);
        let all = [session("v1", 600, Some(0), before), session("v1", 5, Some(0), Setup::default())];
        let (got, offer) = compare(&all, "p", "v2", &now, true);
        assert!(!offer);
        assert_eq!(got[0], Change::Version { from: "v1".into(), to: "v2".into() });
        let mods: Vec<(&str, &str)> = got.iter().filter_map(|c| match c { Change::Mod { id, what, .. } => Some((id.as_str(), *what)), _ => None }).collect();
        assert_eq!(mods, [("a", "updated"), ("b", "on"), ("c", "added"), ("d", "off"), ("e", "removed")]);
        assert_eq!(got.last(), Some(&Change::Option { key: "hdr".into(), from: None, to: Some("1".into()) }));
        assert_eq!(got.len(), 8);
        assert_eq!(compare(&all, "other", "v2", &now, true), (vec![], false), "no history, nothing");
    }

    #[test]
    fn offers_no_mods_after_two_crashes_with_nothing_changed() {
        let s = setup(&[("a", "1", true)], &[]);
        let ok = session("v1", 600, Some(0), s.clone());
        let bad = session("v1", 9, Some(1), s.clone());
        assert!(!compare(&[ok.clone(), bad.clone()], "p", "v1", &s, true).1, "one crash");
        assert!(compare(&[ok.clone(), bad.clone(), bad.clone()], "p", "v1", &s, true).1);
        assert!(compare(&[bad.clone(), bad.clone()], "p", "v1", &s, true).1, "never worked yet, still nothing changed");
        assert!(!compare(&[ok, bad.clone(), bad.clone()], "p", "v1", &s, false).1, "no mods to leave out");
        let clean = Session { no_mods: true, ..bad.clone() };
        assert!(!compare(&[bad, clean], "p", "v1", &s, true).1, "already tried without mods");
    }
}
