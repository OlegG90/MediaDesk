import { defineConfig } from 'vite'

export default defineConfig({
  clearScreen: false,
  server: {
    port: 1422,
    strictPort: true,
    // The Rust side (its target/ holds gigabytes of build output) isn't the
    // page: watching it slows the start down.
    watch: { ignored: ['**/src-tauri/**', '**/crates/**', '**/target/**'] },
  },
  // The app's one page.
  optimizeDeps: { entries: ['index.html'] },
  build: {
    target: 'es2022',
    outDir: 'dist',
    emptyOutDir: true,
  },
})
