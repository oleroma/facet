//! Gives the Windows program its icon, version and manifest.

use rune_update::win_install::resources::{Resources, embed};
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-env-changed=FACET_VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        let version = std::env::var("FACET_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into());
        let packaging = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging");
        let (icon, manifest) = (packaging.join("icon.ico"), packaging.join("facet.manifest"));
        // Task Manager and the "Open with" list show the description as the program's name.
        let all = Resources::new(&icon, &manifest, "Facet.exe", &version).names("Facet", "Facet", "Olex");
        embed(&all).expect("the resources can be written");
    }
}
