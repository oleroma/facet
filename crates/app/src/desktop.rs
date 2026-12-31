//! Facet on a computer: the window, the hidden Facet that waits for the next file, and where things are kept.

use crate::launch::Early;
use crate::prefs::{Bounds, Prefs};
use crate::state::{Line, State};
use facet_library::archive::Archives;
use facet_library::cache::Cache;
use facet_library::downloads::Downloads;
use facet_library::git::GitProgram;
use facet_library::github::{GitHub, Tokens};
use facet_library::web::Internet;
use facet_library::{FORMATS, Library, Res, is_model, is_zip};
use facet_view::gpu::{Kit, keep_shaders, most_samples, save_shaders};
use rune::credentials::Credentials;
use rune::{App, FileDialogOptions, Titlebar, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx, WindowPlacement};
use std::cell::RefCell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const ID: &str = "dev.facet.viewer";
/// Starts a Facet without a window, which opens the next file at once.
const WAIT: &str = "--wait";
/// Ends the one that waits.
const STOP: &str = "--stop";
/// Makes everything that would slow down the next start, without a window. The installer does this.
const PREPARE: &str = "--prepare";
/// The compiled shaders, in the folder of the settings.
const SHADERS: &str = "shaders.bin";
/// The next one waits its turn until the file that was just opened is on screen.
const PAUSE: Duration = Duration::from_millis(2500);
/// Room for downloaded zips.
const DOWNLOADS: u64 = 1 << 30;

/// Where settings and pictures are kept.
pub fn user_folder() -> PathBuf {
    const NAME: &str = "Facet";
    if let Some(p) = std::env::var_os("FACET_USER_DATA") {
        return p.into();
    }
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME")).map(PathBuf::from);
    let home = || std::env::home_dir().unwrap_or_default().join(".config");
    base.unwrap_or_else(home).join(NAME)
}

/// The sign-in, encrypted by the system for this person.
struct Safe {
    store: Credentials,
    known: Mutex<Option<Option<String>>>,
}
impl Safe {
    const SERVICE: &str = "Facet GitHub";
}
impl Tokens for Safe {
    fn get(&self) -> Option<String> {
        let mut known = self.known.lock().unwrap();
        let read = || self.store.read(Self::SERVICE).ok().flatten().and_then(|c| String::from_utf8(c.secret().to_vec()).ok());
        known.get_or_insert_with(read).clone()
    }
    fn set(&self, token: Option<&str>) -> Res<()> {
        let done = match token {
            Some(t) => self.store.write(Self::SERVICE, "token", t.as_bytes()),
            None => self.store.delete(Self::SERVICE).map(|_| ()),
        };
        done.map_err(|e| format!("The sign-in could not be kept: {e}"))?;
        *self.known.lock().unwrap() = Some(token.map(String::from));
        Ok(())
    }
}

pub fn library(folder: &Path, line: &Line) -> Library {
    let line = line.clone();
    let tell = move |path: &str, got: u64| {
        let path = path.to_string();
        line.tell(move |s, _| s.downloaded(&path, got));
    };
    let tokens = Safe { store: Credentials::system(), known: Mutex::default() };
    Library {
        git: Box::new(GitProgram::default()),
        github: GitHub::new(Box::new(Internet::default()), Box::new(tokens)),
        archives: Archives::new(Downloads::new(folder.join("downloads"), DOWNLOADS, Box::new(tell))),
        cache: Cache::new(folder.join("thumbs")),
    }
}

/// The token that git has on this computer.
pub fn git_token() -> Option<String> {
    facet_library::git::github_token()
}
pub fn ask_file_access() {}

/// Asks for models, and zips of them.
fn models_dialog() -> FileDialogOptions {
    let endings: Vec<&str> = FORMATS.iter().copied().chain(["zip"]).collect();
    FileDialogOptions::new().filter("3D models and zips", &endings)
}
pub fn pick(_: &State, tx: &mut Tx, then: impl FnOnce(&mut State, String, &mut Tx) + Send + 'static) {
    tx.open_file(models_dialog(), move |s: &mut State, r, tx| match r {
        Ok(Some(path)) => then(s, path.to_string_lossy().into_owned(), tx),
        Ok(None) => {}
        Err(e) => s.complain(format!("The dialog could not be opened: {e}")),
    });
}
pub fn pick_folder(tx: &mut Tx, then: impl FnOnce(&mut State, String) + Send + 'static) {
    tx.open_folder(FileDialogOptions::default(), move |s: &mut State, r, _| match r {
        Ok(Some(path)) => then(s, path.to_string_lossy().into_owned()),
        Ok(None) => {}
        Err(e) => s.complain(format!("The dialog could not be opened: {e}")),
    });
}
pub fn save_picture(_: &State, name: String, png: Vec<u8>, tx: &mut Tx) {
    let home = std::env::home_dir().unwrap_or_default();
    let pictures = Some(home.join("Pictures")).filter(|p| p.is_dir()).unwrap_or(home);
    let options = FileDialogOptions { directory: Some(pictures), file_name: Some(name), ..Default::default() }.filter("PNG image", &["png"]);
    tx.save_file(options, move |s: &mut State, r, _| match r {
        Ok(Some(path)) => s.work(
            "save",
            move || std::fs::write(&path, png).map(|()| path),
            |s, r, _| match r {
                Ok(path) => s.say(format!("Saved {}", path.file_name().unwrap_or_default().to_string_lossy())),
                Err(e) => s.complain(format!("The picture could not be saved: {e}")),
            },
        ),
        Ok(None) => {}
        Err(e) => s.complain(format!("The dialog could not be opened: {e}")),
    });
}

/// Puts a file in the system's list of recent ones.
#[cfg(not(windows))]
pub fn remember(_: &str) {}
#[cfg(windows)]
pub fn remember(path: &str) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHAddToRecentDocs(flags: u32, what: *const u16);
    }
    /// Says that the file is named by its path in UTF-16.
    const SHARD_PATHW: u32 = 3;
    if facet_library::is_local(path) {
        let wide: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain([0]).collect();
        // SAFETY: the path ends in a zero and outlives the call, which only reads it.
        unsafe { SHAddToRecentDocs(SHARD_PATHW, wide.as_ptr()) }
    }
}

// ---- The program ----

fn again(what: &str) {
    let started = std::env::current_exe().and_then(|exe| Command::new(exe).arg(what).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn());
    if let Err(e) = started {
        eprintln!("Facet could not be started again: {e}");
    }
}
pub fn start_waiting() {
    again(WAIT);
}
pub fn stop_waiting() {
    again(STOP);
}
fn wait_later() {
    std::thread::spawn(|| {
        std::thread::sleep(PAUSE);
        start_waiting();
    });
}

/// The last of the arguments that is a model or a zip.
fn file_in(args: &[OsString], folder: &Path) -> Option<String> {
    let files = args.iter().rev().filter(|a| !a.to_string_lossy().starts_with('-')).map(|a| folder.join(a));
    let known = |p: &PathBuf| p.to_str().is_some_and(|p| is_model(p) || is_zip(p)) && p.is_file();
    files.into_iter().find(known).map(|p| p.to_string_lossy().into_owned())
}

/// Makes the shaders, so the first start finds them.
fn prepare(samples: u32) -> Result<(), String> {
    use rune::render::Gpu;
    rune::gpu::register_wgsl_compiler();
    let gpu = Gpu::try_with_features(Gpu::instance(), None, rune_gpu::Features::empty())?;
    let kit = Kit::new(&gpu.device, most_samples(Some(&gpu.adapter), samples), None);
    // What the window of a computer is drawn in.
    kit.blit(&gpu.device, rune_gpu::TextureFormat::Bgra8Unorm);
    save_shaders();
    rune::warm_gpu_cache()
}

pub fn run() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let has = |what: &str| args.iter().any(|a| a == what);
    let (headless, waits) = (rune::is_headless(), has(WAIT));
    let folder = user_folder();
    let prefs = Prefs::read(&folder);
    rune::set_app_id(ID);
    rune::set_gpu_power_preference(rune_gpu::PowerPreference::HighPerformance);
    keep_shaders(folder.join(SHADERS), crate::VERSION);
    if has(PREPARE) {
        if let Err(e) = prepare(prefs.look.msaa) {
            eprintln!("The next start could not be prepared: {e}");
        }
        return;
    }
    if !headless && (waits || prefs.keep_warm || has(STOP)) {
        // The one that waits takes the file over.
        if !rune::single_instance(ID) || has(STOP) {
            return;
        }
        if !waits {
            rune::release_instance();
            wait_later();
        }
    }
    let file = if headless { std::env::var("FACET_OPEN").ok() } else { file_in(&args, &std::env::current_dir().unwrap_or_default()) };

    let (line, early) = (Line::default(), Early::default());
    if !headless && !waits {
        early.begin(prefs.look.msaa, &line);
    }
    let app = App::new(crate::spec());
    line.connect(app.handle());
    let (mine, kept) = (line.clone(), folder.clone());
    let app = app.init(move || {
        let mut s = State::new(mine.clone(), library(&kept, &mine), kept);
        s.launch.bare = !headless;
        s.launch.with_model = file.is_some();
        match file {
            Some(f) => s.open(&f),
            None if waits => {}
            None => s.start(),
        }
        s
    });
    let app = crate::hooks(app, &line, early.clone()).app_id(ID).titlebar(Titlebar::new(crate::ui::TITLE)).on_placement(placed);
    // Rune's own way to begin without a graphics card, for the first look at the window.
    let shown = line.clone();
    let app = app.cpu_first(rune::CpuFirst::Gpu).on_ready(move |_| shown.tell(|s, _| s.appeared()));
    let app = match prefs.bounds {
        Some(b) => app.window_placement(placement(b)),
        None => app,
    };
    if headless {
        return app.run();
    }
    #[cfg(windows)]
    crate::touchpad::watch(line.clone());
    let app = app.args([]);
    if waits { wait(app, &line, early).run() } else { app.run() }
}

/// Makes this Facet wait without a window for the next file. Then it is a window like any other, and a new one waits.
fn wait(app: App<State>, line: &Line, early: Early) -> App<State> {
    let tray = Mutex::new(tray(app.handle(), line));
    let gone = RefCell::new(false);
    let (handle, line) = (app.handle(), line.clone());
    app.windowless()
        .on_open_args(move |s: &mut State, launch, tx| {
            if launch.args().iter().any(|a| a == STOP) {
                return tx.quit();
            }
            if launch.args().iter().any(|a| a == WAIT) || gone.replace(true) {
                return;
            }
            s.launch.asked = Some(Instant::now());
            early.begin(s.look().msaa, &line);
            drop(tray.lock().unwrap().take());
            rune::release_instance();
            wait_later();
            match file_in(launch.args(), launch.cwd().unwrap_or(Path::new(""))) {
                Some(f) => {
                    s.launch.with_model = true;
                    s.open(&f);
                }
                None => s.start(),
            }
            handle.open();
        })
        .on_close(|_, tx| tx.quit())
}
fn tray(handle: rune::AppHandle<State>, _: &Line) -> Option<Tray> {
    const ICON: &[u8] = include_bytes!("../../../packaging/tray.png");
    let (open, quit) = ("open", "quit");
    let icon = TrayIcon::from_png(ICON).ok()?;
    let spec = TraySpec::new(ID, "Facet", icon).tooltip("Facet").menu(vec![TrayItem::action(open, "Open Facet"), TrayItem::action(quit, "Quit")]);
    let act = move |e| match e {
        // A launch without a file reaches the one that waits, like any other.
        TrayEvent::Activate { .. } => again(""),
        TrayEvent::Menu(id) if id == open => again(""),
        TrayEvent::Menu(id) if id == quit => handle.quit(),
        _ => {}
    };
    Tray::new(spec, act).inspect_err(|e| eprintln!("No icon beside the clock: {e}")).ok()
}

// ---- Where the window was ----

fn placement(b: Bounds) -> WindowPlacement {
    let (at, size) = ((b.x, b.y), (b.width, b.height));
    WindowPlacement {
        position: at,
        content_position: at,
        content_size: size,
        scale: b.scale,
        maximized: b.maximized,
        minimized: false,
        full_screen: false,
        restore: b.maximized.then_some((at, size)),
        display: None,
        work_area: None,
    }
}
fn placed(s: &mut State, p: WindowPlacement, _: &mut Tx) -> bool {
    if p.minimized || p.full_screen {
        return false;
    }
    let (at, size) = p.restore.unwrap_or((p.position, p.content_size));
    let b = Bounds { x: at.0, y: at.1, width: size.0, height: size.1, scale: p.scale, maximized: p.maximized };
    s.keeper.change(move |x| x.bounds = Some(b));
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_found_among_the_arguments() {
        let folder = std::env::temp_dir().join(format!("facet-args-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a b.stl"), "").unwrap();
        let args = |l: &[&str]| l.iter().map(OsString::from).collect::<Vec<_>>();
        let found = file_in(&args(&["--wait", "a b.stl", "missing.stl", "notes.txt"]), &folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found.map(PathBuf::from), Some(folder.join("a b.stl")));
        assert_eq!(file_in(&args(&["-x.stl"]), &folder), None);
    }
}
