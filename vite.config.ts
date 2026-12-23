import { defineConfig } from 'vitest/config'
import preact from '@preact/preset-vite'

export default defineConfig({
  base: './',
  plugins: [preact()],
  build: { outDir: 'build/dist', emptyOutDir: true, target: 'chrome140', chunkSizeWarningLimit: 2000 },
  worker: { format: 'es' },
  test: { include: ['test/**/*.test.ts'] },
})
