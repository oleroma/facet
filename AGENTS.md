# Notes for agents working on Facet

Facet is a Windows 3D model viewer that shows a file's git history beside it and diffs any two versions visually. TypeScript on Electron, with three.js for drawing and Preact for the interface. Read [README.md](README.md) for what it does, its settings, how to build it and a map of the code.

## Checks

- `npm test` (`quick-test`): mesh, diff, STL and OBJ parsing, and git history. About 10 seconds, opens no window, runs on Windows and Linux.
- `npm run typecheck` (`full-check`): Vite doesn't check types, so a build can pass with type errors.
- Nothing tests the window, the 3D view or the other formats. For a change there, run the app and look at it; `node scripts/sample-repo.mjs build/sample` makes a repository to try it on.
- The app runs on Linux under `xvfb-run`, so the interface can be checked in the cloud. `FACET_USER_DATA` points it at another settings folder. Wine can't run the app, only its installer.

## Traps

- The installer force-closes every running Facet (`packaging/installer.nsh`). The `install` hook therefore installs only when none is running. With "Stay ready in the background" on, Facet runs in the tray without a window.
- The installer also registers the file types and the entry in Windows' default apps. Running an unpacked copy does not.
- The version comes from `BUILD_NUMBER` during a pipeline build; the one in `package.json` is only for builds made by hand.
- The list of file formats is repeated in `electron/main.cjs`, `src/store.ts`, `src/ui/app.tsx`, `electron-builder.yml` and `packaging/installer.nsh`. Change all of them together.
- Never use `git log --follow` for the history: it accepts similar files as ancestors, so other models get mixed in.
- Disposing the last material of a shader makes the driver rebuild it later and freezes the view for up to a second. `Viewer.drop` keeps one of each.
- Windows looks for programs in the working folder first, so a repository could bring its own `git.exe`. Always run git through `gitPath()` in `electron/git.cjs`.
- Thumbnails are cached under a key that starts with a version (`t5` in `src/store.ts`). Raise it when their look changes.

## Decisions

- Windows only, no phone version.
- Defaults are the fastest and least distracting look, with no visual noise when comparing. Anything more (shadows, corner shading, markers) is switched on separately.
- Smooth shading and view inertia are off by default.
- Olex's models are often exported again, so new triangles on an unchanged curve don't count as changes unless that is switched on.
- Each build makes only the installer, no portable zip (Olex, 2026-12-23).

## Docs

`README.md` is the only doc. Update it when a setting, a key, the build or the layout of the code changes.
