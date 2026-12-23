// Removes build outputs: the page and the Rust target dir.
// Both are made again by the next build (`npm run build:web` / `npm run build`).
// Run with `npm run clean`. Deliberately keeps node_modules (dev dependency),
// `.dev-data` (the settings of an app started from `target`) and the cargo
// registry outside the repo.
import { rmSync } from 'node:fs'

// Resolved from this file, so running it from another directory is safe.
for (const dir of ['apps/mediadesk/dist', 'target']) {
  rmSync(new URL(`../${dir}`, import.meta.url), { recursive: true, force: true })
  console.log(`removed ${dir}`)
}
