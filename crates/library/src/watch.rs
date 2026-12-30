//! Tells when a file on disk has changed.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

/// Looking at the file itself also works on network drives and when an exporter replaces the file.
const LOOK_EVERY: Duration = Duration::from_millis(400);

/// Watches until it is dropped.
pub struct Watch(Arc<AtomicBool>);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub fn watch(file: PathBuf, changed: impl Fn() + Send + 'static) -> Watch {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::Builder::new()
        .name("watch".into())
        .spawn(move || {
            let stamp = || -> Option<(SystemTime, u64)> { fs::metadata(&file).and_then(|m| Ok((m.modified()?, m.len()))).ok() };
            let (mut known, mut last) = (stamp(), stamp());
            while !stopped.load(Ordering::Relaxed) {
                std::thread::sleep(LOOK_EVERY);
                let now = stamp();
                // Big exports take several writes, so wait until it looks the same twice.
                if now.is_some() && now != known && now == last && !stopped.load(Ordering::Relaxed) {
                    known = now;
                    changed();
                }
                last = now;
            }
        })
        .expect("a thread can start");
    Watch(stop)
}
