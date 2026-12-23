// Removes build outputs: the page and the Rust target dir.
// Both are made again by the next build (`npm run build:web` / `npm run build`).
// Run with `npm run clean`. Deliberately keeps node_modules (dev dependency)
// and the cargo registry outside the repo.
// An app started from `target` keeps its settings (mediadesk.json) beside its exe,
// so those go too.
import { rmSync } from 'node:fs'

// Resolved from this file, so running it from another directory is safe.
for (const dir of ['apps/mediadesk/dist', 'target']) {
  rmSync(new URL(`../${dir}`, import.meta.url), { recursive: true, force: true })
  console.log(`removed ${dir}`)
}
