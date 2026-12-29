use serde::{Deserialize, Serialize};
use std::path::Path;

/// One play session the launcher opened, kept per port and version.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub port: String,
    pub tag: String,
    pub start: u64,
    pub seconds: u64,
    pub code: Option<i32>,
    /// Closed with "Encerrar" in the launcher.
    pub stopped: bool,
    /// Ended with an exit code other than 0, without "Encerrar".
    pub crashed: bool,
    pub fps: Option<Fps>,
    #[serde(default)]
    pub no_mods: bool,
    /// Mods and options it started with, to tell what changed after a crash.
    #[serde(default)]
    pub setup: Option<crate::since::Setup>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fps {
    pub avg: f64,
    /// Needs every frame; the ports' log only gives 200-frame windows, so it stays empty for now.
    pub low1: Option<f64>,
    pub samples: usize,
}

/// Average FPS from the lines the larp-family runtimes print every ~200 frames
/// ("40.0 fps, 25.0 ms/frame (...)"; Revive docs/BENCHMARKING.md L96-97). Every window has the
/// same frame count, so the session average is 1000 / mean(ms per frame), not the mean of the fps.
/// `None` with fewer than 3 windows: a short session or a port that prints nothing.
pub fn fps_from_log(text: &str) -> Option<Fps> {
    let ms: Vec<f64> = text
        .lines()
        .filter_map(|line| {
            let (before, after) = line.split_once(" fps, ")?;
            let fps: f64 = before.rsplit(' ').next()?.parse().ok()?;
            let ms: f64 = after.split_once(" ms/frame")?.0.trim().parse().ok()?;
            (fps > 0.0 && ms > 0.0 && ms < 10_000.0).then_some(ms)
        })
        .collect();
    (ms.len() >= 3).then(|| Fps { avg: 1000.0 / (ms.iter().sum::<f64>() / ms.len() as f64), low1: None, samples: ms.len() })
}

const KEEP: usize = 20;
// The last session that ended well stays even when older than that: it is what a crash is compared with.

pub fn load(path: &Path) -> Vec<Session> {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Appends and keeps the last 20 sessions of each port.
pub fn add(path: &Path, session: Session) -> Result<(), String> {
    let mut all = load(path);
    all.push(session);
    let mut seen = std::collections::BTreeMap::<String, usize>::new();
    let mut good = std::collections::BTreeSet::new();
    let mut kept: Vec<Session> = all
        .into_iter()
        .rev()
        .filter(|s| {
            let n = seen.entry(s.port.clone()).or_default();
            *n += 1;
            let last_good = crate::since::good(s) && good.insert(s.port.clone());
            *n <= KEEP || last_good
        })
        .collect();
    kept.reverse();
    let body = serde_json::to_vec_pretty(&kept).map_err(|e| e.to_string())?;
    crate::cache::atomic_write(path, &body).map_err(|e| e.to_string())
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub tag: String,
    pub sessions: usize,
    pub seconds: u64,
    pub crashes: usize,
    pub fps_avg: Option<f64>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub seconds: u64,
    pub versions: Vec<Version>,
    pub recent: Vec<Session>,
}

/// Play time, sessions and crashes by version (newest version first) and the last 10 sessions.
pub fn history(all: &[Session], port: &str) -> History {
    let mine: Vec<&Session> = all.iter().filter(|s| s.port == port).collect();
    let mut versions: Vec<Version> = vec![];
    for s in mine.iter().rev() {
        let i = match versions.iter().position(|v| v.tag == s.tag) {
            Some(i) => i,
            None => {
                versions.push(Version { tag: s.tag.clone(), sessions: 0, seconds: 0, crashes: 0, fps_avg: None });
                versions.len() - 1
            }
        };
        let v = &mut versions[i];
        v.sessions += 1;
        v.seconds += s.seconds;
        v.crashes += usize::from(s.crashed);
    }
    for v in &mut versions {
        let fps: Vec<f64> = mine.iter().filter(|s| s.tag == v.tag).filter_map(|s| s.fps.map(|f| f.avg)).collect();
        v.fps_avg = (!fps.is_empty()).then(|| fps.iter().sum::<f64>() / fps.len() as f64);
    }
    History { seconds: mine.iter().map(|s| s.seconds).sum(), versions, recent: mine.iter().rev().take(10).map(|s| (*s).clone()).collect() }
}

pub fn crashed(code: Option<i32>, stopped: bool) -> bool {
    !stopped && code.is_some_and(|c| c != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(port: &str, tag: &str, seconds: u64, code: Option<i32>, fps: Option<f64>) -> Session {
        Session {
            port: port.into(),
            tag: tag.into(),
            start: 0,
            seconds,
            code,
            stopped: false,
            crashed: crashed(code, false),
            fps: fps.map(|avg| Fps { avg, low1: None, samples: 10 }),
            no_mods: false,
            setup: None,
        }
    }

    #[test]
    fn fps_from_runtime_lines() {
        let log = "2026-12-19T10:00:00Z INFO vx_gpu::host: times between presents over 200 frames: shortest 19.0 ms, median 24.5\n\
            2026-12-19T10:00:05Z INFO vx_gpu::host: 40.0 fps, 25.0 ms/frame (gpu 20.1), 8200 draws/frame; x\n\
            2026-12-19T10:00:10Z INFO vx_gpu::host: 20.0 fps, 50.0 ms/frame (gpu 40.0), 8100 draws/frame\n\
            noise fps, abc ms/frame\n\
            2026-12-19T10:00:20Z INFO vx_gpu::host: 40.0 fps, 25.0 ms/frame (gpu 20.1)\n";
        let f = fps_from_log(log).unwrap();
        assert_eq!(f.samples, 3);
        assert!((f.avg - 30.0).abs() < 1e-9, "1000 / mean(25, 50, 25) = 30, not the mean of the fps (33.3)");
        assert_eq!(f.low1, None);
        assert_eq!(fps_from_log("1.0 fps, 1000.0 ms/frame\n2.0 fps, 500 ms/frame"), None, "too few windows");
        assert_eq!(fps_from_log(""), None);
    }

    #[test]
    fn keeps_last_twenty_per_port() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sessoes.json");
        assert!(load(&path).is_empty());
        for i in 0..25 {
            add(&path, s("a", "v1", i, Some(0), None)).unwrap();
        }
        add(&path, s("b", "v1", 1, Some(0), None)).unwrap();
        let all = load(&path);
        assert_eq!(all.iter().filter(|x| x.port == "a").count(), 20);
        assert_eq!(all.iter().find(|x| x.port == "a").unwrap().seconds, 5, "oldest ones go first");
        assert_eq!(all.last().unwrap().port, "b");
        let good = Session { setup: Some(Default::default()), ..s("c", "v1", 600, Some(0), None) };
        add(&path, good.clone()).unwrap();
        for i in 0..22 {
            add(&path, s("c", "v2", i, Some(1), None)).unwrap();
        }
        let c: Vec<Session> = load(&path).into_iter().filter(|x| x.port == "c").collect();
        assert_eq!((c.len(), &c[0]), (21, &good), "the last good one is not pushed out by crashes");
        std::fs::write(&path, b"{ broken").unwrap();
        assert!(load(&path).is_empty());
    }

    #[test]
    fn history_by_version() {
        let all = [
            s("a", "v1", 600, Some(0), Some(30.0)),
            s("a", "v1", 300, Some(-1073741819), None),
            s("b", "v9", 999, Some(0), None),
            s("a", "v2", 60, Some(0), Some(40.0)),
            s("a", "v2", 60, Some(0), Some(50.0)),
        ];
        let h = history(&all, "a");
        assert_eq!(h.seconds, 1020);
        assert_eq!(h.versions[0], Version { tag: "v2".into(), sessions: 2, seconds: 120, crashes: 0, fps_avg: Some(45.0) });
        assert_eq!(h.versions[1], Version { tag: "v1".into(), sessions: 2, seconds: 900, crashes: 1, fps_avg: Some(30.0) });
        assert_eq!(h.recent.len(), 4);
        assert_eq!(h.recent[0].tag, "v2");
        assert!(!crashed(Some(1), true), "Encerrar is not a crash");
        assert!(!crashed(None, false) && !crashed(Some(0), false) && crashed(Some(1), false));
        assert_eq!(history(&all, "z").versions, []);
    }
}
