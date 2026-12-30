//! What Facet remembers between sessions, in one small file.

use crate::place::Widths;
use crate::thumbs::Previews;
use facet_library::shelf::Kept;
use facet_view::Look;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Panels {
    pub tree: bool,
    pub history: bool,
    pub view: bool,
}

impl Default for Panels {
    fn default() -> Self {
        Panels { tree: true, history: true, view: false }
    }
}

/// Where the window was.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Pixels for each point there.
    pub scale: f64,
    pub maximized: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub look: Look,
    pub panels: Option<Panels>,
    pub widths: Widths,
    pub previews: Previews,
    /// The repositories on GitHub that were added. The first is the one that opens next time.
    pub repositories: Vec<Kept>,
    pub bounds: Option<Bounds>,
    /// Keeps a hidden Facet ready, so that files open at once.
    pub keep_warm: bool,
}

const FILE: &str = "facet.json";

impl Prefs {
    pub fn read(folder: &Path) -> Self {
        std::fs::read(folder.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    fn write(&self, folder: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(folder)?;
        // A crash in the middle of writing must not lose everything, so the finished file takes the place of the old one.
        let fresh = folder.join(format!("{FILE}.{}", std::process::id()));
        std::fs::write(&fresh, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&fresh, folder.join(FILE))
    }
}

type Change = Box<dyn FnOnce(&mut Prefs) + Send>;

/// Writes changes on a thread of its own. Each goes into the file as it is then, because another window may have changed
/// something else in it.
pub struct Keeper(std::sync::mpsc::Sender<Change>);

impl Keeper {
    pub fn new(folder: PathBuf) -> Self {
        let (send, get) = std::sync::mpsc::channel::<Change>();
        let write = move || {
            /// Several changes in a row, such as those of a slider, are written once.
            const PAUSE: std::time::Duration = std::time::Duration::from_millis(200);
            while let Ok(first) = get.recv() {
                std::thread::sleep(PAUSE);
                let mut p = Prefs::read(&folder);
                first(&mut p);
                get.try_iter().for_each(|change| change(&mut p));
                if let Err(e) = p.write(&folder) {
                    eprintln!("The settings could not be saved: {e}");
                }
            }
        };
        std::thread::Builder::new().name("settings".into()).spawn(write).expect("a thread can start");
        Keeper(send)
    }
    pub fn change(&self, f: impl FnOnce(&mut Prefs) + Send + 'static) {
        self.0.send(Box::new(f)).expect("the thread runs as long as Facet does");
    }
}
