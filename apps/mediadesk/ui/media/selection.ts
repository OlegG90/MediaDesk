import type { Item } from './library'
import { isOffline } from './library'

/** The files ticked in the list. Only those that are shown and can be reached are ever in it. */
export class Selection {
  private keys = new Set<string>()
  /** The files that can be ticked, in the order of the list. */
  private shown: Item[] = []
  /** Where a range starts: the file last clicked. */
  private anchor: string | null = null

  get items(): Item[] {
    return this.shown.filter(({ entry }) => this.keys.has(entry.key))
  }

  get isAll(): boolean {
    return this.shown.length > 0 && this.keys.size === this.shown.length
  }

  /** Whether nothing but these files is ticked. */
  isWithin(items: Item[]): boolean {
    const keys = new Set(items.map(({ entry }) => entry.key))
    return [...this.keys].every((key) => keys.has(key))
  }

  has(key: string): boolean {
    return this.keys.has(key)
  }

  /** The list shows other files now: those gone from it are no longer ticked. */
  show(items: Item[]): void {
    this.shown = items.filter(({ source }) => !isOffline(source))
    const keys = new Set(this.shown.map(({ entry }) => entry.key))
    this.keys = new Set([...this.keys].filter((key) => keys.has(key)))
    if (this.anchor !== null && !keys.has(this.anchor)) this.anchor = null
  }

  /** Ticks a file or takes its tick off. */
  toggle(key: string): void {
    if (!this.shown.some(({ entry }) => entry.key === key)) return
    if (!this.keys.delete(key)) this.keys.add(key)
    this.anchor = key
  }

  /** Ticks every file from the one last clicked to this one. */
  extend(key: string): void {
    const at = (wanted: string | null): number => this.shown.findIndex(({ entry }) => entry.key === wanted)
    const [from, to] = [at(this.anchor), at(key)]
    if (to < 0) return
    if (from < 0) this.anchor = key
    const [first, last] = from < 0 ? [to, to] : [Math.min(from, to), Math.max(from, to)]
    for (const { entry } of this.shown.slice(first, last + 1)) this.keys.add(entry.key)
  }

  all(): void {
    this.keys = new Set(this.shown.map(({ entry }) => entry.key))
  }

  clear(): void {
    this.keys.clear()
    this.anchor = null
  }
}
