//! What differs between a computer and a phone.

use crate::state::State;
use facet_library::FORMATS;
use rune::{FileDialogOptions, Tx};

/// Whether this is the app for a phone.
pub const PHONE: bool = cfg!(target_os = "android");

#[cfg(target_os = "android")]
pub use crate::android::{ask_file_access, git_token, pick, remember, save_picture};
#[cfg(not(target_os = "android"))]
pub use crate::desktop::{ask_file_access, git_token, pick, remember, save_picture};

/// The endings of the files that can be opened: models, and zips of them.
pub fn endings() -> Vec<&'static str> {
    FORMATS.iter().copied().chain(["zip"]).collect()
}
pub fn models_dialog() -> FileDialogOptions {
    FileDialogOptions::new().filter("3D models and zips", &endings())
}

/// Shows the page of the system where Facet can be made the program for models. Only the person can choose that.
pub fn make_default(s: &mut State, tx: &mut Tx) {
    const FACET: &str = "ms-settings:defaultapps?registeredAppUser=Facet";
    const ALL: &str = "ms-settings:defaultapps";
    if cfg!(windows) && tx.open_url(FACET).is_err() {
        super::ui::browse(s, ALL, tx);
    }
}
pub fn reveal(s: &mut State, file: &str, tx: &mut Tx) {
    if let Err(e) = tx.reveal_path(file) {
        s.complain(format!("The folder could not be opened: {e}"));
    }
}

/// Starts or ends the hidden Facet that waits for the next file.
pub fn keep_warm(on: bool) {
    #[cfg(not(target_os = "android"))]
    if on {
        crate::desktop::start_waiting()
    } else {
        crate::desktop::stop_waiting()
    }
    #[cfg(target_os = "android")]
    let _ = on;
}
