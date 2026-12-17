// Builds Book Reader's page into MediaHub's public files, as `books.html`. They
// keep their places from the root: the page asks for `/assets` and `/pdfjs`.
import { rename } from 'node:fs/promises'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { build } from 'vite'

const root = dirname(fileURLToPath(import.meta.resolve('book-reader/package.json')))
const outDir = resolve(import.meta.dirname, '../apps/mediahub/ui/public')
await build({ root, configFile: join(root, 'vite.config.ts'), logLevel: 'warn', build: { outDir, emptyOutDir: true } })
await rename(join(outDir, 'index.html'), join(outDir, 'books.html'))
