import { defineConfig } from 'vite'

// One config for every app: the root is the app's `ui` folder, given on the command line.
export default defineConfig({
  clearScreen: false,
  server: {
    port: 1422,
    strictPort: true,
  },
  build: {
    target: 'es2022',
    outDir: '../dist',
    emptyOutDir: true,
  },
})
