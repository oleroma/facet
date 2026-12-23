# Facet

A fast 3D model viewer for Windows. If the open file is in a git repository, its history shows beside it, and any two versions can be compared visually: green is material added, red is material removed, amber is vertices that moved.

Opens STL, OBJ, GLB, glTF, PLY, 3MF, FBX, DAE, OFF, 3DS, AMF and WRL. The app shells out to the `git` on your PC, so Git for Windows must be installed for the history; Git LFS files work too.

## Using it

- Open a file with the Open button, by dropping it on the window, or by making Facet the default viewer (View settings, App).
- Pick a version in the history to compare it with the current file, "What this commit changed" to see one commit, or "Compare with" for any other file. Dropping a file with Ctrl held compares it too.
- Seven ways to compare: Changes, Heatmap, Overlay, Swipe, Side by side, Morph and Blink.

| Key | Does | Key | Does |
| --- | --- | --- | --- |
| Home / F | Home view / fit to view | 1 to 7 | Way to compare |
| E / W / G | Outline edges / wireframe / grid | Space (hold) | Show the old version |
| O / B | Orthographic / dimensions | N / P | Next / previous change |
| X / M | Cut open / measure | Up / Down | Newer / older version |
| S / Shift+S | Next / previous shading | Left / Right | Previous / next model in the folder |
| H / V | History / view settings | Esc | Stop measuring or comparing |
| Ctrl+O | Open | Ctrl+Shift+C | Copy picture |
| F11 | Full screen | | |

## Settings

They are in the View panel (V) and are kept between sessions, except those that belong to one file, such as the cut and the limit below which differences are ignored.

- **Look:** Clean (the default: fastest, shows only changes) or Detailed (shadows, corner shading, markers), antialiasing, refining when still, resolution.
- **Light:** environment, brightness, direction, exposure, corner shading, shadows, tone.
- **Model:** colour, smooth shading, outline edges, wireframe, marking inside-out faces.
- **Camera and backdrop:** field of view, orthographic, inertia, grid, backdrop, up axis.
- **Differences:** colours (Git, colour-blind, neon), which markers to show, and whether new triangles on an unchanged curve count as changes.
- **App:** make Facet the default viewer, and stay ready in the background so files open at once.

## Building

Needs Node.js 22 or newer.

| Command | Does |
| --- | --- |
| `npm install` | Installs the packages |
| `npm start` | Builds the page and runs the app |
| `npm test` | Runs the mesh, diff, parser and git tests |
| `npm run typecheck` | Checks the types |
| `npm run dist` | Makes the installer and the portable zip in `build/release/` (on Linux this needs `wine`) |
| `node scripts/sample-repo.mjs build/sample` | Writes a sample repository to try the app on |

Everything built goes in `build/`, which git ignores. The shared pipeline builds the same way with the hooks in `.agents/hooks/`, and numbers its versions `0.1.<build number>`. The installer isn't code signed, so Windows may warn about it.

## Map of the code

| Path | What is there |
| --- | --- |
| `electron/main.cjs` | Main process: windows, tray, file access, what the page may read |
| `electron/git.cjs` | Git: history of a file across renames, old versions, LFS, watching the file |
| `electron/preload.cjs`, `src/host.ts` | The bridge between the page and the main process |
| `src/store.ts` | App state and actions: opening, comparing, thumbnails, saved settings |
| `src/engine/` | `parse.ts` (STL, OBJ) and `load.ts` (every format), `mesh.ts` (topology, normals, outline edges), `diff.ts` (the diff itself), `pool.ts` (calls to the worker), `shapes.ts` (shapes for the tests) |
| `src/workers/worker.ts` | Runs loading and diffing off the main thread |
| `src/view/` | `viewer.ts` (rendering), `shaders.ts`, `controls.ts` (camera) |
| `src/ui/` | Interface: `app.tsx` (panels and keys), `overlay.tsx` (labels over the picture), `bits.tsx` (small controls), `style.css` |
| `packaging/` | Icons and the installer script, used by `electron-builder.yml` |
| `scripts/` | The sample repository, and package installation for the hooks |
| `test/` | Tests: `engine.test.ts` and `git.test.ts` |
