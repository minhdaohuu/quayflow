//! Quayflow engine: one per Windows user (FR-19), loopback API (FR-20), automation loop.

pub mod accounts;
pub mod core;
pub mod http;
pub mod inspect;
pub mod journal;
pub mod lanes_ops;
pub mod paths;
pub mod reconcile;
pub mod recovery;
pub mod report;
pub mod transition;
pub mod views;

pub use crate::core::{Engine, Shared};
pub use paths::{DataDir, EngineConn};

use qf_model::time::now_ms;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The single-instance lock, held for the engine's lifetime. Dropping it releases the lock.
pub struct InstanceLock {
    _file: std::fs::File,
}

/// Single-instance lock: `engine.lock` held open without write sharing for the engine's
/// lifetime, holding our PID (informational). Another engine cannot open it while we run;
/// the OS closes the handle when an engine crashes, so the next engine simply takes it.
/// Returns `None` when another engine runs.
#[cfg(windows)]
pub fn take_instance_lock(dd: &DataDir) -> Result<Option<InstanceLock>, String> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(FILE_SHARE_READ)
        .open(dd.engine_lock());
    match opened {
        Ok(mut f) => {
            f.set_len(0).map_err(|e| e.to_string())?;
            f.write_all(std::process::id().to_string().as_bytes())
                .map_err(|e| e.to_string())?;
            Ok(Some(InstanceLock { _file: f }))
        }
        // ERROR_SHARING_VIOLATION 32, ERROR_LOCK_VIOLATION 33: another engine holds it.
        Err(e) if matches!(e.raw_os_error(), Some(32) | Some(33)) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Single-instance lock (Unix): an advisory `flock` on `engine.lock`, held for the engine's
/// lifetime. The kernel drops it when the process ends, crashed or not.
#[cfg(not(windows))]
pub fn take_instance_lock(dd: &DataDir) -> Result<Option<InstanceLock>, String> {
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dd.engine_lock())
        .map_err(|e| e.to_string())?;
    match f.try_lock() {
        Ok(()) => {
            f.set_len(0).map_err(|e| e.to_string())?;
            f.write_all(std::process::id().to_string().as_bytes())
                .map_err(|e| e.to_string())?;
            Ok(Some(InstanceLock { _file: f }))
        }
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(e.to_string()),
    }
}

pub fn release_instance_lock(dd: &DataDir, lock: InstanceLock) {
    if EngineConn::read(dd).is_some_and(|c| c.pid == std::process::id()) {
        let _ = std::fs::remove_file(dd.engine_json());
    }
    // The lock file itself stays: it is only a lock while an engine holds it open.
    drop(lock);
}

/// Where the engine listens: loopback only, on a port the OS picks.
const LISTEN: &str = "127.0.0.1:0";

/// At most this many listener reopens per `REOPEN_WINDOW`; past that the engine stops, so a
/// listener that keeps failing releases the instance lock instead of spinning.
const MAX_REOPENS: usize = 5;
const REOPEN_WINDOW: Duration = Duration::from_secs(60);

/// The engine's HTTP side: one listener and its workers.
///
/// tiny_http ends its accept thread on any `accept()` error (a client that resets before the
/// accept, a brief shortage of file descriptors) and drops the listener; the error reaches one
/// worker. The engine must then open a new listener, or stop: an engine that runs without one
/// holds the instance lock, and every later start gives up on it.
struct Front {
    port: u16,
    /// Tells this front's workers to finish; set when the front is replaced or closed.
    stop: Arc<AtomicBool>,
    /// The accept error that ended the listener, once one did.
    failed: Arc<Mutex<Option<String>>>,
    workers: Vec<std::thread::JoinHandle<()>>,
    /// Tests stand in for tiny_http's accept error here (it cannot be forced from outside).
    #[cfg(test)]
    inject: Arc<Mutex<Option<std::io::Error>>>,
}

impl Front {
    fn open(engine: &Shared, addr: &str) -> Result<Front, String> {
        let server = Arc::new(tiny_http::Server::http(addr).map_err(|e| e.to_string())?);
        let port = server.server_addr().to_ip().map(|a| a.port()).ok_or("no port")?;
        let stop = Arc::new(AtomicBool::new(false));
        let failed: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        #[cfg(test)]
        let inject: Arc<Mutex<Option<std::io::Error>>> = Arc::new(Mutex::new(None));
        let mut workers = vec![];
        for _ in 0..crate::http::HTTP_WORKERS {
            let (s, e, stop, failed) = (server.clone(), engine.clone(), stop.clone(), failed.clone());
            #[cfg(test)]
            let inject = inject.clone();
            workers.push(std::thread::spawn(move || {
                while !e.shutdown.load(Ordering::SeqCst) && !stop.load(Ordering::SeqCst) {
                    // Its own statement: a guard in the match would be held through the wait.
                    #[cfg(test)]
                    let injected = inject.lock().unwrap_or_else(|p| p.into_inner()).take();
                    #[cfg(test)]
                    let next = match injected {
                        Some(err) => Err(err),
                        None => s.recv_timeout(Duration::from_millis(500)),
                    };
                    #[cfg(not(test))]
                    let next = s.recv_timeout(Duration::from_millis(500));
                    match next {
                        // `handle` answers a panicking route with 500; this guard keeps the
                        // worker alive should anything else in the request handling panic.
                        Ok(Some(req)) => {
                            let _ =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::http::handle(&e, req)));
                        }
                        Ok(None) => {}
                        // tiny_http sends an error only when its accept thread has ended.
                        Err(err) => {
                            failed
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .get_or_insert(err.to_string());
                            break;
                        }
                    }
                }
            }));
        }
        Ok(Front {
            port,
            stop,
            failed,
            workers,
            #[cfg(test)]
            inject,
        })
    }

    fn failed(&self) -> Option<String> {
        self.failed.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Let the workers go without waiting: one may be in a long poll. Each ends after its
    /// current request, and the listener closes when the last one drops the server.
    fn release(self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Stop the workers and wait for them (the engine is stopping).
    fn close(self) {
        self.stop.store(true, Ordering::SeqCst);
        for w in self.workers {
            let _ = w.join();
        }
    }
}

/// Publish where the engine listens, for the Mod and the CLI.
fn write_conn(dd: &DataDir, engine: &Shared, port: u16, started_at: i64) -> Result<(), String> {
    let conn = EngineConn {
        port,
        token: engine.token.clone(),
        pid: std::process::id(),
        protocol: qf_model::PROTOCOL,
        version: qf_model::ENGINE_VERSION.into(),
        started_at,
    };
    qf_vault::atomic_write(
        &dd.engine_json(),
        serde_json::to_string(&conn).map_err(|e| e.to_string())?.as_bytes(),
    )
    .map_err(|e| e.to_string())
}

/// Replace a front whose listener ended: open a new one, publish its port (a client that
/// cannot connect reads engine.json again), then let the old workers go. Returns None, with
/// the engine told to stop, when no new listener opens or reopens come too often; the
/// instance lock is then released and the next start runs a fresh engine.
fn reopen(
    old: Front,
    error: &str,
    engine: &Shared,
    dd: &DataDir,
    addr: &str,
    started_at: i64,
    reopens: &mut Vec<std::time::Instant>,
) -> Option<Front> {
    engine.log(
        "warn",
        "http.listener_lost",
        serde_json::json!({"port": old.port, "error": error}),
    );
    let now = std::time::Instant::now();
    reopens.retain(|t| now.duration_since(*t) < REOPEN_WINDOW);
    let opened = if reopens.len() >= MAX_REOPENS {
        Err(format!("{MAX_REOPENS} reopens within {} s", REOPEN_WINDOW.as_secs()))
    } else {
        Front::open(engine, addr).and_then(|f| match write_conn(dd, engine, f.port, started_at) {
            Ok(()) => Ok(f),
            Err(e) => {
                f.release();
                Err(e)
            }
        })
    };
    old.release();
    match opened {
        Ok(f) => {
            reopens.push(now);
            engine.log("info", "http.reopened", serde_json::json!({"port": f.port}));
            Some(f)
        }
        Err(e) => {
            engine.log("error", "http.reopen_failed", serde_json::json!({"error": e}));
            engine.shutdown.store(true, Ordering::SeqCst);
            engine.events_cv.notify_all();
            None
        }
    }
}

/// Run the engine until stopped. Returns Ok(false) when another engine already runs.
pub fn serve(dd: DataDir, default_env: qf_adapter::Env, tick: Duration) -> Result<bool, String> {
    dd.ensure().map_err(|e| e.to_string())?;
    let Some(lock) = take_instance_lock(&dd)? else {
        return Ok(false);
    };
    let result = (|| {
        let engine = Engine::new(dd.clone(), default_env, std::env::var_os("QUAYFLOW_OFFLINE").is_some())?;
        let started_at = now_ms();
        let mut front = Some(Front::open(&engine, LISTEN)?);
        if let Some(f) = &front {
            write_conn(&dd, &engine, f.port, started_at)?;
        }
        let mut reopens = vec![];
        let mut last = std::time::Instant::now() - tick;
        while !engine.shutdown.load(Ordering::SeqCst) {
            if let Some(error) = front.as_ref().and_then(Front::failed) {
                front = front
                    .take()
                    .and_then(|f| reopen(f, &error, &engine, &dd, LISTEN, started_at, &mut reopens));
                continue;
            }
            if last.elapsed() >= tick {
                let e = engine.clone();
                // A panic in one tick must not take the engine down.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| e.tick()));
                // Ready even when the first tick panicked: a waiting request must not wait on.
                engine.first_tick_done.store(true, Ordering::SeqCst);
                last = std::time::Instant::now();
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        if let Some(f) = front {
            f.close();
        }
        engine.log("info", "engine.stop", serde_json::json!({}));
        Ok(true)
    })();
    release_instance_lock(&dd, lock);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::time::Instant;

    fn engine() -> (tempfile::TempDir, DataDir, Shared) {
        let dir = tempfile::tempdir().unwrap();
        let dd = DataDir::at(&dir.path().join("qf"));
        dd.ensure().unwrap();
        let env = qf_adapter::Env::default_at(&dir.path().join("home"));
        let e = Engine::new(dd.clone(), env, true).unwrap();
        (dir, dd, e)
    }

    /// The status line of a request without the token (403 from a live front), or None when
    /// nothing listens on the port.
    fn status(port: u16) -> Option<String> {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(b"GET /v1/state HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .ok()?;
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out.lines().next().map(str::to_string)
    }

    fn until(what: &str, mut f: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !f() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn logged(dd: &DataDir) -> String {
        let mut all = String::new();
        for f in std::fs::read_dir(dd.logs()).unwrap() {
            all += &std::fs::read_to_string(f.unwrap().path()).unwrap();
        }
        all
    }

    fn fail(front: &Front) {
        *front.inject.lock().unwrap() = Some(std::io::Error::from(std::io::ErrorKind::ConnectionAborted));
        until("the accept error to reach a worker", || front.failed().is_some());
    }

    #[test]
    fn a_lost_listener_is_reopened_on_a_new_port_and_published() {
        let (_dir, dd, e) = engine();
        let front = Front::open(&e, LISTEN).unwrap();
        write_conn(&dd, &e, front.port, 42).unwrap();
        let old = front.port;
        assert!(status(old).unwrap().contains("403"), "the first listener answers");

        fail(&front);
        let error = front.failed().unwrap();
        let mut reopens = vec![];
        let new = reopen(front, &error, &e, &dd, LISTEN, 42, &mut reopens).expect("a new listener");

        assert!(!e.shutdown.load(Ordering::SeqCst), "the engine keeps running");
        assert_ne!(new.port, old);
        assert!(status(new.port).unwrap().contains("403"), "the new listener answers");
        let conn = EngineConn::read(&dd).unwrap();
        assert_eq!(
            (conn.port, conn.token.as_str(), conn.started_at),
            (new.port, e.token.as_str(), 42)
        );
        // The old workers end and drop the old server, which closes its listener.
        until("the old port to refuse", || status(old).is_none());
        let log = logged(&dd);
        assert!(
            log.contains("\"http.listener_lost\"") && log.contains("\"http.reopened\""),
            "{log}"
        );

        // A second loss is handled the same way.
        fail(&new);
        let error = new.failed().unwrap();
        let third = reopen(new, &error, &e, &dd, LISTEN, 42, &mut reopens).expect("another listener");
        assert!(status(third.port).unwrap().contains("403"));
        third.close();
    }

    #[test]
    fn when_no_listener_opens_the_engine_stops() {
        let (_dir, dd, e) = engine();
        let front = Front::open(&e, LISTEN).unwrap();
        fail(&front);
        let error = front.failed().unwrap();
        assert!(reopen(front, &error, &e, &dd, "256.0.0.1:0", 42, &mut vec![]).is_none());
        assert!(
            e.shutdown.load(Ordering::SeqCst),
            "the engine stops and serve releases the lock"
        );
        assert!(logged(&dd).contains("\"http.reopen_failed\""));
    }

    #[test]
    fn a_listener_that_keeps_failing_stops_the_engine() {
        let (_dir, dd, e) = engine();
        let front = Front::open(&e, LISTEN).unwrap();
        fail(&front);
        let error = front.failed().unwrap();
        let mut reopens = vec![Instant::now(); MAX_REOPENS];
        assert!(reopen(front, &error, &e, &dd, LISTEN, 42, &mut reopens).is_none());
        assert!(e.shutdown.load(Ordering::SeqCst));
    }
}
