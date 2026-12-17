import type { SectionView } from './section'

/** Coming back to the window rescans the folders, but not more often than this. */
const RESCAN_AFTER = 60_000

/** Rescans the sections' folders now, and when the window is back in front. */
export function rescanOnFocus(sections: SectionView[]): void {
  let scanned = -Infinity
  const rescan = (): void => {
    if (performance.now() - scanned < RESCAN_AFTER) return
    scanned = performance.now()
    for (const section of sections) section.rescan()
  }
  rescan()
  window.addEventListener('focus', rescan)
}
