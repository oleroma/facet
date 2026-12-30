# Facet

A fast 3D model viewer for Windows and Android. If the open file is in a git repository, its history shows beside it, and any two versions can be compared visually: green is material added, red is material removed, amber is vertices that moved.

Opens STL, OBJ, GLB, glTF, PLY, 3MF, FBX, DAE, OFF, 3DS, AMF and WRL. Git LFS files work too. On Windows the history needs Git for Windows; the Android app reads repositories itself, needs Android 16, and needs access to all files to see the repository around a model.

## Using it

- Open a file with the Open button, by dropping it on the window, or by making Facet the default viewer (Settings, App).
- The panel on the left shows the repository as a tree of the folders that hold models. Click a model to open it. Models that git ignores are left out, until you open one from an ignored folder: then that folder's models show too, until Facet quits. Names in green are not committed yet, names in yellow have changed since the last commit. Type in "Find a model" to search them by file or folder name; Up, Down and Enter open one.
- A zip opens like a model. The panel then shows the models in it, and the one with the open model's name can be compared. "Compare with" takes a zip too.
- Drag the edge of a side panel to resize it, or double-click the edge to reset it.
- Pick a version in the history to compare it with the current file, "What this commit changed" to see one commit, or "Compare with" for any other file. Dropping a file with Ctrl held compares it too.
- Seven ways to compare: Changes, Heatmap, Overlay, Swipe, Side by side, Morph and Blink.
- On Android, also open or share a model to Facet from another app. A copy handed over by another app has no history; opening the file with Facet's own Open button has.
- On a Windows precision touchpad: two fingers move the view and pinch to zoom, both at the same time. Lift one of them to turn the view with the other, and put it back to go on moving. Two fingers also turn it while Shift is held.
- On a touch screen: one finger turns, two fingers move and zoom, a tap while comparing shows the distance there, and Back closes what is open.

### GitHub

Paste a token in the settings, under GitHub, and the panel on the left shows the repositories that the token was made for. If it is only one, Facet opens it right away. "Repo link" opens any public repository by its name, or with a link to it, to a model, a branch or a pull request; on the phone it is in the menu under the name at the top of the panel. Facet starts in the repository that was open last, with the model that was open in it.

The panel then has four lists:

- Files: the models of a branch, with their full history, without a clone.
- Pulls: the models a pull request changes, each compared with how it was.
- Releases and Builds: the zips and models attached to releases, and the files GitHub Actions kept. A zip opens in place like a folder. The model in it that has the name of the open one gets a Compare button; if none has, Facet asks which one it is.

A cloned repository has the same lists.

Public files need no sign-in. For private repositories, for history and for builds, make a [token](https://github.com/settings/personal-access-tokens) that may read contents, pull requests and actions of the repositories you choose, or on Windows use the sign-in git already has. Facet only reads from GitHub. The token is kept encrypted on the device, never reaches the page, and is not sent to the servers that hold the downloads.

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

Every version in the history has a small picture of what it changed. Facet draws the ones on screen first and keeps them in its settings folder, so each is drawn only once. The picture button above the repository's models draws all of them in advance: every version of every model. It can be stopped and goes on later where it was. It never downloads anything, so versions that are only on a server (Git LFS, partial clones) are left out, as are files over 80 MB.

## Settings

They are in the View panel (V) and are kept between sessions, except those that belong to one file, such as the cut and the limit below which differences are ignored.

- **Look:** Clean (the default: fastest, shows only changes, and smooths the picture once the view is still) or Detailed (shadows, corner shading, markers), antialiasing, refining when still, resolution.
- **Light:** environment, brightness, direction, exposure, corner shading, shadows, tone.
- **Model:** colour, smooth shading, outline edges, wireframe, marking inside-out faces.
- **Camera and backdrop:** field of view, orthographic, inertia, grid, backdrop, up axis.
- **Trackpad:** which keys turn the view while held (Shift by default), and speed.
- **Differences:** colours (Git, colour-blind, neon), which markers to show, and whether new triangles on an unchanged curve count as changes.
- **App:** make Facet the default viewer, and stay ready in the background so files open at once (Windows only; Android does this itself).

## Building

Needs Node.js 22 or newer, and for the Android app JDK 17 and the Android SDK (platform 36).

| Command | Does |
| --- | --- |
| `npm install` | Installs the packages |
| `npm start` | Builds the page and runs the app |
| `npm test` | Runs the mesh, diff, parser, preview, touch, touchpad, tree, zip, download, GitHub and git tests |
| `npm run typecheck` | Checks the types |
| `npm run dist` | Makes the installer in `build/release/` (on Linux this needs `wine`) |
| `npm run build`, then `./gradlew assembleDebug` in `android/` | Makes the APK in `build/android/app/outputs/apk/debug/` |
| `./gradlew testDebugUnitTest` in `android/` | Runs the Android app's tests |
| `node scripts/sample-repo.mjs build/sample` | Writes a sample repository to try the app on |

Everything built goes in `build/`, which git ignores. The shared pipeline builds the same way with the hooks in `.agents/hooks/`, and numbers its versions `0.1.<build number>`. The installer isn't code signed, so Windows may warn about it. The APK is signed with the key in `~/.android-keys/facet.env`, or in CI with the one in the repository's secrets; without one, a build made by hand gets Android's debug key.

## Map of the code

| Path | What is there |
| --- | --- |
| `electron/main.cjs` | Main process: windows, tray, file access, what the page may read |
| `electron/git.cjs` | Git: history of a file across renames, old versions, the models of a repository, LFS, watching the file |
| `electron/github.cjs` | GitHub on Windows: keeps the token and sends the page's requests |
| `electron/downloads.cjs`, `electron/fetch-once.cjs` | Files of releases and builds: downloads them once, keeps the latest 2 GB (1 GB on the phone) and reads parts of them |
| `electron/touchpad.cjs` | Reads the fingers on a precision touchpad from Windows |
| `electron/preload.cjs`, `src/host.ts` | The bridge between the page and the main process |
| `src/host-android.ts` | The same bridge on Android |
| `android/app/src/main/java/dev/facet/viewer/` | The Android app around the page: `MainActivity.kt` (the web view, opening and sharing), `Bridge.kt` (what the page may call), `Storage.kt` (files), `GitHistory.kt` and `Lfs.kt` (history), `GitHub.kt` (the token and requests), `Downloads.kt` (files of releases and builds) |
| `src/github.ts` | GitHub addresses, repositories, history, versions, pull requests, releases and builds; the list of file formats |
| `src/zip.ts`, `src/archive.ts` | Reads zips piece by piece; the models in them, on disk or on GitHub |
| `src/files.ts` | Sends each file call to the disk, GitHub or a zip, by its address |
| `src/shelf.ts` | The repositories that were opened, the last one first |
| `src/tree.ts` | Turns a list of models into folders, searches it, and finds the open model in a zip |
| `src/store.ts` | App state and actions: opening, comparing, saved settings |
| `src/thumbs.ts` | The previews of versions: the cache, the queue, and a whole repository in advance |
| `src/engine/` | `parse.ts` (STL, OBJ) and `load.ts` (every format), `prepare.ts` (the first steps with any model), `mesh.ts` (topology, normals, outline edges), `diff.ts` (the diff itself), `pool.ts` (calls to the worker), `shapes.ts` (shapes for the tests) |
| `src/workers/` | Off the main thread: `worker.ts` (loading and diffing), `thumbs.ts` (several of these compare versions for the previews), `painter.ts` (draws the previews) |
| `src/view/` | `viewer.ts` (the main picture), `painter.ts` (the previews), `parts.ts` (the materials, surfaces and lines of both), `shaders.ts`, `controls.ts` (camera), `pad.ts` (touchpad gestures) |
| `src/ui/` | Interface: `app.tsx` (panels and keys), `tree.tsx` (the panel on the left), `models.tsx` (its rows), `bundles.tsx` (its pull requests, releases and builds), `match.tsx` (asks which model in a zip is meant), `grip.tsx` (dragging the edges of the panels), `github.tsx` (signing in and choosing repositories), `overlay.tsx` (labels over the picture), `bits.tsx` (small controls), `style.css` |
| `packaging/` | Icons and the installer script, used by `electron-builder.yml` |
| `scripts/` | The sample repository, and package installation for the hooks |
| `test/` | Tests of the page and the Windows app; the Android app's are in `android/app/src/test/` |
