# Facet

A fast 3D model viewer for Windows that shows a file's git history beside it and diffs any two versions visually.

- `npm install`, then `npm start` runs the app. `npm test` runs the engine and git tests.
- `npm run dist` builds the installer into `release/`. On Linux this needs `wine`.
- `node scripts/sample-repo.mjs <folder>` writes a sample repository to try it on.

| Folder | What is there |
| --- | --- |
| `electron/` | Main process: windows, file access, git |
| `src/engine/` | Parsers, mesh preparation, the diff itself (`diff.ts`), file formats |
| `src/view/` | Renderer, shaders, camera |
| `src/ui/` | Interface |
