//! Files of releases and builds, downloaded from GitHub once and kept until newer ones need the room.

use crate::Res;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// How often progress is told.
const TELL_EVERY: Duration = Duration::from_millis(100);
/// How a download ends that was stopped by hand.
pub const STOPPED: &str = "Stopped";
const PART: &str = "part";
const PIECE: usize = 1 << 16;

/// Hears how much of a download is here.
pub type Tell = Box<dyn Fn(&str, u64) + Send + Sync>;

pub struct Downloads {
    folder: PathBuf,
    /// What all kept downloads together may take.
    room: u64,
    tell: Tell,
    running: Mutex<HashMap<String, Arc<Load>>>,
}

#[derive(Default)]
struct Load {
    stop: AtomicBool,
    turn: Mutex<()>,
}

impl Downloads {
    pub fn new(folder: PathBuf, room: u64, tell: Tell) -> Self {
        Downloads { folder, room, tell, running: Mutex::default() }
    }

    /// Where the file at this path of GitHub's API is kept.
    pub fn place(&self, path: &str) -> Res<PathBuf> {
        let parts: Vec<&str> = path.split('/').collect();
        let name = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c));
        let number = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
        match parts[..] {
            ["", "repos", o, n, "releases", "assets", id] if name(o) && name(n) && number(id) => Ok(self.folder.join(format!("release-{id}"))),
            ["", "repos", o, n, "actions", "artifacts", id, "zip"] if name(o) && name(n) && number(id) => Ok(self.folder.join(format!("build-{id}"))),
            _ => Err("Bad address".into()),
        }
    }

    /// Downloads a file unless it is here already. A second call for the same one waits for the first.
    pub fn get(&self, path: &str, fetch: impl Fn() -> Res<Box<dyn Read + Send>>) -> Res<PathBuf> {
        let file = self.place(path)?;
        let load = self.running.lock().unwrap().entry(path.into()).or_default().clone();
        let turn = load.turn.lock().unwrap();
        // Used now, so it is the last to go.
        let here = File::options().append(true).open(&file).and_then(|f| f.set_modified(SystemTime::now())).is_ok();
        let done = if here { Ok(()) } else { self.load(path, &file, &load.stop, fetch) };
        drop(turn);
        self.running.lock().unwrap().remove(path);
        done?;
        if !here {
            self.tidy(&file);
        }
        Ok(file)
    }

    pub fn stop(&self, path: &str) {
        if let Some(l) = self.running.lock().unwrap().get(path) {
            l.stop.store(true, Ordering::Relaxed);
        }
    }

    fn load(&self, path: &str, file: &Path, stop: &AtomicBool, fetch: impl Fn() -> Res<Box<dyn Read + Send>>) -> Res<()> {
        let text = |e: std::io::Error| e.to_string();
        fs::create_dir_all(&self.folder).map_err(text)?;
        let aside = file.with_extension(format!("{}.{PART}", std::process::id()));
        let run = || {
            let mut from = fetch()?;
            let mut to = File::create(&aside).map_err(text)?;
            let mut piece = vec![0; PIECE];
            let (mut got, mut told) = (0, Instant::now());
            loop {
                if stop.load(Ordering::Relaxed) {
                    return Err(STOPPED.into());
                }
                let n = from.read(&mut piece).map_err(text)?;
                if n == 0 {
                    break;
                }
                to.write_all(&piece[..n]).map_err(text)?;
                got += n as u64;
                if told.elapsed() > TELL_EVERY {
                    told = Instant::now();
                    (self.tell)(path, got);
                }
            }
            drop(to);
            fs::rename(&aside, file).map_err(text)
        };
        run().inspect_err(|_| {
            // It may not have come far enough to be there.
            let _ = fs::remove_file(&aside);
        })
    }

    /// Removes the downloads that were used longest ago, until the rest fits.
    fn tidy(&self, last: &Path) {
        let mut kept: Vec<(SystemTime, u64, PathBuf)> = fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .filter_map(|e| {
                let (e, m) = e.ok().and_then(|e| Some((e.path(), e.metadata().ok()?)))?;
                (e.extension().is_none_or(|x| x != PART)).then_some((m.modified().ok()?, m.len(), e))
            })
            .collect();
        kept.sort();
        let mut total: u64 = kept.iter().map(|k| k.1).sum();
        for (_, size, file) in kept.iter().filter(|k| k.2 != last) {
            if total <= self.room {
                return;
            }
            if fs::remove_file(file).is_ok() {
                total -= size;
            }
        }
    }
}
