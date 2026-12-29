use std::io::{Read, Write};
use std::time::Duration;

/// A Discord that stops answering never holds the pipe longer than this.
const LIMIT: Duration = Duration::from_secs(2);

/// A pipe another thread can unblock: its pending read or write is aborted.
pub trait Pipe: Read + Write {
    fn canceller(&self) -> Box<dyn Fn() + Send>;
}

impl Pipe for std::fs::File {
    #[cfg(windows)]
    fn canceller(&self) -> Box<dyn Fn() + Send> {
        use std::os::windows::io::AsRawHandle;
        let handle = self.as_raw_handle() as usize;
        Box::new(move || {
            // SAFETY: `within` joins this thread before the exchange returns, so the handle is still open.
            let _ = unsafe { windows::Win32::System::IO::CancelIoEx(windows::Win32::Foundation::HANDLE(handle as _), None) };
        })
    }

    #[cfg(not(windows))]
    fn canceller(&self) -> Box<dyn Fn() + Send> {
        Box::new(|| {})
    }
}

/// Runs one exchange with Discord. Past the limit the pipe's pending read or write is aborted (again
/// every 200 ms, in case it had not started yet), so the exchange fails instead of holding the pipe.
fn within<P: Pipe, T>(pipe: &mut P, exchange: impl FnOnce(&mut P) -> T) -> T {
    let cancel = pipe.canceller();
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let watch = std::thread::spawn(move || {
        let mut next = LIMIT;
        while wait.recv_timeout(next) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            cancel();
            next = Duration::from_millis(200);
        }
    });
    let out = exchange(pipe);
    drop(done);
    let _ = watch.join();
    out
}

// Discord's local IPC: each message is op (u32 LE) + length (u32 LE) + JSON.
pub fn frame(op: u32, body: &serde_json::Value) -> Vec<u8> {
    let json = body.to_string();
    let mut out = Vec::with_capacity(8 + json.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(json.as_bytes());
    out
}

fn read_frame(pipe: &mut impl Read) -> std::io::Result<(u32, serde_json::Value)> {
    let mut head = [0u8; 8];
    pipe.read_exact(&mut head)?;
    let op = u32::from_le_bytes(head[..4].try_into().unwrap());
    let len = u32::from_le_bytes(head[4..].try_into().unwrap()) as usize;
    if len > 64 * 1024 {
        return Err(std::io::Error::other("frame too big"));
    }
    let mut body = vec![0; len];
    pipe.read_exact(&mut body)?;
    Ok((op, serde_json::from_slice(&body).unwrap_or_default()))
}

/// While a port runs: its name and play time; otherwise just that the launcher is open.
pub fn activity(game: Option<&str>, started: u64, pid: u32) -> serde_json::Value {
    let activity = match game {
        Some(port) => serde_json::json!({
            "details": crate::portwatch::clean(port, 100),
            "state": tr!("Aberto pelo ImagicTheLauncher"),
            "timestamps": { "start": started }
        }),
        None => {
            serde_json::json!({ "details": tr!("No ImagicTheLauncher"), "state": tr!("Escolhendo um port") })
        }
    };
    serde_json::json!({ "cmd": "SET_ACTIVITY", "nonce": started.to_string(), "args": { "pid": pid, "activity": activity } })
}

fn handshake<P: Read + Write>(pipe: &mut P, client_id: &str) -> std::io::Result<()> {
    pipe.write_all(&frame(
        0,
        &serde_json::json!({ "v": 1, "client_id": client_id }),
    ))?;
    let (op, _) = read_frame(pipe)?;
    if op != 1 {
        return Err(std::io::Error::other("discord refused the handshake"));
    }
    Ok(())
}

fn send<P: Read + Write>(pipe: &mut P, body: &serde_json::Value) -> std::io::Result<()> {
    pipe.write_all(&frame(1, body))?;
    match read_frame(pipe)? {
        (1, reply) if reply["evt"] != "ERROR" => Ok(()),
        (_, reply) => Err(std::io::Error::other(format!(
            "discord refused the activity: {reply}"
        ))),
    }
}

/// Closes the pipe (the presence goes with it). With an update stuck on the pipe, the close waits
/// for it on its own thread; updates arriving meanwhile are dropped by `show`, so none is erased.
pub fn clear<P: Send + 'static>(slot: &std::sync::Arc<std::sync::Mutex<Option<P>>>) {
    match slot.try_lock() {
        Ok(mut pipe) => *pipe = None,
        Err(_) => {
            let slot = slot.clone();
            std::thread::spawn(move || *slot.lock().unwrap() = None);
        }
    }
}

/// Updates the presence on the open pipe, reconnecting once if Discord was closed or restarted;
/// the presence lasts while the pipe stays open.
pub fn show<P: Pipe>(
    slot: &std::sync::Mutex<Option<P>>,
    open: impl FnOnce() -> Option<P>,
    client_id: &str,
    game: Option<&str>,
    started: u64,
) {
    // Another update is stuck on a Discord that does not answer: this one is dropped, so threads
    // never pile up waiting for the pipe.
    let Ok(mut pipe) = slot.try_lock() else { return };
    let body = activity(game, started, std::process::id());
    if pipe.as_mut().is_some_and(|p| within(p, |p| send(p, &body)).is_ok()) {
        return;
    }
    *pipe = open().and_then(|mut p| {
        within(&mut p, |p| handshake(p, client_id).is_ok() && send(p, &body).is_ok()).then_some(p)
    });
}

#[cfg(windows)]
pub fn open() -> Option<std::fs::File> {
    (0..10).find_map(|n| {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!(r"\\.\pipe\discord-ipc-{n}"))
            .ok()
    })
}

#[cfg(not(windows))]
pub fn open() -> Option<std::fs::File> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        input: std::io::Cursor<Vec<u8>>,
        output: Vec<u8>,
    }

    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.input.read(buf)
        }
    }

    impl Write for Fake {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.output.write(buf)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Pipe for Fake {
        fn canceller(&self) -> Box<dyn Fn() + Send> {
            Box::new(|| {})
        }
    }

    /// A Discord that takes the message and never answers: a read waits until it is aborted.
    struct Silent {
        aborted: std::sync::mpsc::Receiver<()>,
        abort: std::sync::mpsc::Sender<()>,
    }

    impl Read for Silent {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            let _ = self.aborted.recv();
            Err(std::io::Error::other("aborted"))
        }
    }

    impl Write for Silent {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Pipe for Silent {
        fn canceller(&self) -> Box<dyn Fn() + Send> {
            let abort = self.abort.clone();
            Box::new(move || {
                let _ = abort.send(());
            })
        }
    }

    #[test]
    fn a_silent_discord_lets_go_of_the_pipe() {
        let (abort, aborted) = std::sync::mpsc::channel();
        let slot = std::sync::Mutex::new(Some(Silent { aborted, abort }));
        let start = std::time::Instant::now();
        show(&slot, || None, "123", Some("VODKA"), 1);
        assert!(start.elapsed() < LIMIT * 5, "never stuck for good: {:?}", start.elapsed());
        assert!(slot.lock().unwrap().is_none(), "the stuck pipe is dropped");
        assert!(slot.try_lock().is_ok(), "the next update gets the pipe");
    }

    #[test]
    fn frames_and_handshake() {
        let f = frame(0, &serde_json::json!({"v":1}));
        assert_eq!(&f[..8], &[0, 0, 0, 0, 7, 0, 0, 0]);
        assert_eq!(&f[8..], br#"{"v":1}"#);

        let ok = || frame(1, &serde_json::json!({"evt":"READY"}));
        let slot = std::sync::Mutex::new(None);
        let replies = [ok(), ok()].concat();
        show(
            &slot,
            || {
                Some(Fake {
                    input: std::io::Cursor::new(replies),
                    output: vec![],
                })
            },
            "123",
            None,
            1700000000,
        );
        let pipe = slot.lock().unwrap().take().expect("connected");
        let mut sent = std::io::Cursor::new(pipe.output);
        let (op, hello) = read_frame(&mut sent).unwrap();
        assert_eq!((op, hello["client_id"].as_str()), (0, Some("123")));
        let (_, idle) = read_frame(&mut sent).unwrap();
        assert_eq!(idle["args"]["activity"]["details"], "No ImagicTheLauncher");

        let mut open = Fake {
            input: std::io::Cursor::new(ok()),
            output: vec![],
        };
        send(&mut open, &activity(Some("VODKA"), 1700000000, 1)).unwrap();
        let (op, set) = read_frame(&mut std::io::Cursor::new(open.output)).unwrap();
        assert_eq!(op, 1);
        assert_eq!(set["args"]["activity"]["details"], "VODKA");
        assert_eq!(set["args"]["activity"]["timestamps"]["start"], 1700000000);

        let closed = || {
            Some(Fake {
                input: std::io::Cursor::new(frame(2, &serde_json::json!({"code":4000}))),
                output: vec![],
            })
        };
        let slot = std::sync::Mutex::new(None);
        show(&slot, closed, "123", None, 1);
        assert!(
            slot.lock().unwrap().is_none(),
            "a refused handshake leaves no pipe"
        );
    }

    #[test]
    fn an_update_never_waits_behind_one_stuck_on_the_pipe() {
        let slot: std::sync::Arc<std::sync::Mutex<Option<Fake>>> = Default::default();
        let stuck = slot.lock().unwrap();
        let (done, wait) = std::sync::mpsc::channel();
        let other = slot.clone();
        std::thread::spawn(move || {
            show(&other, || None, "123", Some("VODKA"), 1);
            let _ = done.send(());
        });
        assert!(wait.recv_timeout(std::time::Duration::from_secs(2)).is_ok(), "the second update is dropped, not queued");
        drop(stuck);
        clear(&slot);
        assert!(slot.lock().unwrap().is_none());
    }

    // Manual check against the Discord running on this PC: cargo test real_discord -- --ignored
    #[test]
    #[ignore]
    fn real_discord() {
        let slot = std::sync::Mutex::new(None);
        show(
            &slot,
            open,
            crate::config::DISCORD_CLIENT_ID,
            None,
            crate::config::now(),
        );
        assert!(
            slot.lock().unwrap().is_some(),
            "Discord accepted the app ID"
        );
        std::thread::sleep(std::time::Duration::from_secs(8));
    }
}
