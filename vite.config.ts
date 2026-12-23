import { defineConfig } from 'vitest/config'
import preact from '@preact/preset-vite'

export default defineConfig({
  base: './',
  plugins: [preact()],
  build: { outDir: 'build/dist', emptyOutDir: true, target: 'chrome140', chunkSizeWarningLimit: 2000 },
  worker: { format: 'es' },
  // The git tests start dozens of programs, which takes seconds on a slow Windows machine.
  test: { include: ['test/**/*.test.ts'], testTimeout: 30_000 },
})
