# Facet

A fast 3D model viewer for Windows and Android. If the open file is in a git repository, its history shows beside it, and any two versions can be compared visually: green is material added, red is material removed, amber is vertices that moved.

Opens STL, OBJ, GLB, glTF, PLY, 3MF, FBX, DAE, OFF, 3DS, AMF and WRL. Git LFS files work too. On Windows the history needs Git for Windows; the Android app reads repositories itself, needs Android 16, and needs access to all files to see the repository around a model.

## Using it

- Open a file with the Open button, by dropping it on the window, or by making Facet the default viewer (Settings, App).
- The panel on the left shows the repository as a tree of the folders that hold models. Click a model to open it; the camera stays where it is, and Home or F shows the whole model. Models that git ignores are left out, until you open one from an ignored folder: then that folder's models show too, until Facet quits. Names in green are not committed yet, names in yellow have changed since the last commit. Type in "Find a model" to search them by file or folder name; Up, Down and Enter open one.
- A zip opens like a model. The panel then shows the models in it, and the one with the open model's name can be compared. "Compare with" takes a zip too.
- Drag the edge of a side panel to resize it, or double-click the edge to reset it.
- Pick a version in the history to compare it with the current file, "What this commit changed" to see one commit, or "Compare with" for any other file. Dropping a file with Ctrl held compares it too.
- Seven ways to compare: Changes, Heatmap, Overlay, Swipe, Side by side, Morph and Blink.
- On Android, also open or share a model to Facet from another app; it replaces the open one, because Facet has one window there. A copy handed over by another app has no history; opening the file with Facet's own Open button has.
- On a Windows precision touchpad: two fingers move the view and pinch to zoom, both at the same time. Lift one of them to turn the view with the other, and put it back to go on moving. Two fingers also turn it while Shift is held.
- On a touch screen: one finger turns, two fingers move and zoom, a tap while comparing shows the distance there, and Back closes what is open.

### GitHub

Paste a token in the settings, under GitHub, and the panel on the left shows the repositories that the token was made for. If it is only one, Facet opens it right away. "Repo link" opens any public repository by its name, or with a link to it, to a model, a branch or a pull request; on the phone it is in the menu under the name at the top of the panel. Facet starts in the repository that was open last, with the model that was open in it.

The panel then has four lists:

- Files: the models of a branch, with their full history, without a clone.
- Pulls: the models a pull request changes, each compared with how it was.
- Releases and Builds: the zips and models attached to releases, and the files GitHub Actions kept. A zip opens in place like a folder. The model in it that has the name of the open one gets a Compare button; if none has, Facet asks which one it is.

A cloned repository has the same lists.

Public files need no sign-in. For private repositories, for history and for builds, make a [token](https://github.com/settings/personal-access-tokens) that may read contents, pull requests and actions of the repositories you choose, or on Windows use the sign-in git already has. Facet only reads from GitHub. The token is kept encrypted on the device, and is not sent to the servers that hold the downloads.

| Key | Does | Key | Does |
| --- | --- | --- | --- |
| Home / F | Home view / fit to view | 1 to 7 | Way to compare |
| E / W / G | Outline edges / wireframe / grid | Space (hold) | Show the old version |
| O / B | Orthographic / dimensions | N / P | Next / previous change |
| X / M | Cut open / measure | Up / Down | Newer / older version |
| S / Shift+S | Next / previous shading | Left / Right | Previous / next model in the folder |
| T / H / V | Repository / history / view settings | Esc | Stop measuring or comparing |
| Ctrl+O | Open | Ctrl+F | Find a model in the repository |
| F11 | Full screen | Ctrl+Shift+C | Copy picture |

### Previews

Every version in the history has a small picture, always from the same side and without perspective. The switch above them says what they show. Whichever it is, clicking a version compares it with the open file:

- Plain (the default): the version alone.
- Changed: what its commit changed.
- Compare: how the current file differs from it.

Facet draws only the pictures that are on screen. It keeps those of Plain and Changed in its settings folder, so each is drawn once. Those of Compare are drawn again each time, because the current file changes. Files over 80 MB (20 MB on GitHub) have no picture.

## Settings

They are in the settings panel (V) and are kept between sessions, except those that belong to one file, such as the cut and the limit below which differences are ignored.

- **Look:** Clean (the default: fastest, shows only changes, and smooths the picture once the view is still) or Detailed (shadows, corner shading, markers), antialiasing, refining when still, resolution.
- **Light:** environment, brightness, direction, exposure, corner shading, shadows, tone.
- **Model:** colour, smooth shading, outline edges (off by default), wireframe, marking inside-out faces.
- **Camera and backdrop:** field of view, orthographic, inertia, grid, backdrop, up axis.
- **Trackpad:** which keys turn the view while held (Shift by default), and speed.
- **Differences:** colours (Git, colour-blind, neon), which markers to show, and whether new triangles on an unchanged curve count as changes.
- **App:** make Facet the default viewer, and stay ready in the background so files open at once (Windows only; Android does this itself). At the bottom, on a computer, how long the last start took: until the window was there, and until the model was.

## Building

Facet is written in Rust with [Rune](https://github.com/anomalyco/rune), which draws the interface on the graphics card; there is no web engine in it. Rune is not released yet, so `Cargo.toml` names one commit of it.

Needs [rustup](https://rustup.rs), which gets the right Rust by itself, and git. On Windows also Microsoft's C++ build tools; for the Android app JDK 17 and the Android SDK (platform 36 and the NDK that `android/app/build.gradle.kts` names).

| Command | Does |
| --- | --- |
| `cargo run --release` | Builds and runs the app |
| `cargo test --workspace` | Runs the engine, view, git, GitHub, zip and app tests |
| `cargo clippy --workspace --all-targets` | Checks the code |
| `bash packaging/installer.sh build/target/release/facet.exe 0.1.0 build/release/Facet-Setup-0.1.0.exe` | Makes the installer (on Linux this needs `nsis`) |
| `./gradlew assembleDebug` in `android/` | Makes the APK in `build/android/app/outputs/apk/debug/` |
| `./gradlew testDebugUnitTest` in `android/` | Runs the Android app's own tests |
| `cargo run --example sample -- build/sample` | Writes a sample repository to try the app on |

Everything built goes in `build/`, which git ignores. The shared pipeline builds the same way with the hooks in `.agents/hooks/`, and numbers its versions `0.1.<build number>`. The installer isn't code signed, so Windows may warn about it. The APK is signed with the key in `~/.android-keys/facet.env`, or in CI with the one in the repository's secrets; without one, a build made by hand gets Android's debug key.

A debug build can draw a picture of itself without a window, also on a computer without a graphics card: `FACET_OPEN=<model> facet --snap picture.png --settle`. `FACET_USER_DATA` points Facet at another settings folder.

### Starting fast

Windows compiles a program's shaders anew at every start unless the program keeps them, so Facet keeps them in `shaders.bin` in its settings folder. A new version makes them again: the installer runs `Facet.exe --prepare` for that, which opens no window. The graphics card gets ready while the window opens, and the window shows first, without the model.

## Map of the code

| Path | What is there |
| --- | --- |
| `crates/engine/` | Models, without any drawing: `load/` and `parse.rs` (every format), `mesh.rs` (topology, normals, outline edges), `diff.rs` (the diff itself), `rigid.rs` (parts that only moved), `scene.rs` (textures and materials), `bvh.rs` (what is under the pointer), `model.rs` (all of it for one model), `shapes.rs` (shapes for the tests) |
| `crates/library/` | Where models come from: `git.rs` (history across renames, old versions, LFS), `github.rs`, `archive.rs` (zips), `downloads.rs` (keeps the latest files of releases and builds), `tree.rs` (folders and search), `shelf.rs` (repositories that were opened), `cache.rs` (the previews on disk), `watch.rs` (the open file changing). `lib.rs` sends each call to the disk, GitHub or a zip by its address, and has the list of formats |
| `crates/view/` | The picture: `camera.rs` (turning, moving, zooming), `pad.rs` (touchpad gestures), `look.rs` (every setting of the picture), `viewer.rs` (what is shown), `painter.rs` (the previews), `gpu/` (drawing it, and `shaders.rs`, which keeps the compiled shaders) |
| `crates/app/src/` | The app: `state.rs` (everything it knows), `open.rs`, `compare.rs`, `github.rs` and `thumbs.rs` (what it does), `prefs.rs` (saved settings), `keys.rs`, `gfx.rs` (puts the picture in the window), `launch.rs` (starting fast) |
| `crates/app/src/ui/` | Interface: `mod.rs` (the window), `title.rs`, `stage.rs` (gestures and labels over the picture), `corner.rs` (numbers), `compare.rs` (the bar for comparing), `tree.rs`, `bundles.rs` and `github.rs` (the panel on the left), `matching.rs` (asks which model in a zip is meant), `history.rs`, `settings.rs`, `bits.rs` (small controls) |
| `crates/app/src/desktop.rs`, `touchpad.rs` | Computers only: the tray, staying ready in the background, dialogs, and the fingers on a precision touchpad |
| `crates/app/src/android.rs` | Android only: calls `Host.kt` for what needs Android's own libraries |
| `android/app/src/main/java/dev/facet/viewer/` | `MainActivity.kt` (the window, opening and sharing), `Host.kt` (what Rust may call), `Storage.kt` (files), `GitHistory.kt` and `Lfs.kt` (history), `TokenStore.kt` (the GitHub sign-in) |
| `packaging/` | Icons, the manifest and the installer script |
