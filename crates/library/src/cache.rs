//! Small files kept between sessions, for the pictures of versions.

use crate::Res;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

pub struct Cache {
    folder: PathBuf,
    writes: AtomicU64,
}

const KEY_LENGTH: std::ops::RangeInclusive<usize> = 8..=200;

impl Cache {
    pub fn new(folder: PathBuf) -> Self {
        Cache { folder, writes: AtomicU64::new(0) }
    }
    fn place(&self, key: &str) -> Res<PathBuf> {
        let plain = key.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c)) && !key.starts_with('.');
        if !plain || !KEY_LENGTH.contains(&key.len()) {
            return Err("Bad cache key".into());
        }
        Ok(self.folder.join(&key[..2]).join(key))
    }
    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        fs::read(self.place(key).ok()?).ok()
    }
    pub fn has(&self, key: &str) -> bool {
        self.place(key).is_ok_and(|p| p.is_file())
    }
    pub fn put(&self, key: &str, data: &[u8]) -> Res<()> {
        let to = self.place(key)?;
        // Written aside first, so that a crash or a second window never leaves half a file.
        let aside = to.with_file_name(format!("{key}.{}.{}", std::process::id(), self.writes.fetch_add(1, Ordering::Relaxed)));
        let write = || {
            fs::create_dir_all(to.parent().unwrap_or(&self.folder))?;
            fs::write(&aside, data)?;
            fs::rename(&aside, &to)
        };
        write().map_err(|e| e.to_string())
    }
}
