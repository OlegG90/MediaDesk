import type { Source } from '../shared/types'
import type { Item } from './library'
import { isOffline } from './library'

/** A folder in the open one, with the files in it and below. */
export interface Folder {
  source: Source
  /** Its way down from the source. */
  path: string[]
  inside: Item[]
}

/** A row that can be ticked: a file, or a folder. */
export type Row = { item: Item } | { folder: Folder }

/** What tells a row from the others; a folder's can't be a file's. */
export function keyOf(row: Row): string {
  return 'item' in row ? row.item.entry.key : `\0${row.folder.path.join('/')}`
}

/** Whether the key `keyOf` gave is a folder's. */
export const isFolderKey = (key: string): boolean => key.startsWith('\0')

export const sourceOf = (row: Row): Source => ('item' in row ? row.item.source : row.folder.source)

/** The files and folders ticked in the list. Only those that are shown and can be reached are ever in it. */
export class Selection {
  private keys = new Set<string>()
  /** The rows that can be ticked, in the order of the list. */
  private shown: Row[] = []
  /** Where a range starts: the row last clicked. */
  private anchor: string | null = null

  get rows(): Row[] {
    return this.shown.filter((row) => this.keys.has(keyOf(row)))
  }

  get isAll(): boolean {
    return this.shown.length > 0 && this.keys.size === this.shown.length
  }

  /** Whether nothing but these rows is ticked. */
  isWithin(rows: Row[]): boolean {
    const keys = new Set(rows.map(keyOf))
    return [...this.keys].every((key) => keys.has(key))
  }

  has(key: string): boolean {
    return this.keys.has(key)
  }

  /** The list shows other rows now: those gone from it are no longer ticked. */
  show(rows: Row[]): void {
    this.shown = rows.filter((row) => !isOffline(sourceOf(row)))
    const keys = new Set(this.shown.map(keyOf))
    this.keys = new Set([...this.keys].filter((key) => keys.has(key)))
    if (this.anchor !== null && !keys.has(this.anchor)) this.anchor = null
  }

  /** Ticks a row or takes its tick off. */
  toggle(key: string): void {
    if (!this.shown.some((row) => keyOf(row) === key)) return
    if (!this.keys.delete(key)) this.keys.add(key)
    this.anchor = key
  }

  /** Ticks every row from the one last clicked to this one. */
  extend(key: string): void {
    const at = (wanted: string | null): number => this.shown.findIndex((row) => keyOf(row) === wanted)
    const [from, to] = [at(this.anchor), at(key)]
    if (to < 0) return
    if (from < 0) this.anchor = key
    const [first, last] = from < 0 ? [to, to] : [Math.min(from, to), Math.max(from, to)]
    for (const row of this.shown.slice(first, last + 1)) this.keys.add(keyOf(row))
  }

  all(): void {
    this.keys = new Set(this.shown.map(keyOf))
  }

  clear(): void {
    this.keys.clear()
    this.anchor = null
  }
}

/** The files the rows stand for, each once: a ticked file may be in a ticked folder. */
export function filesOf(rows: Row[]): Item[] {
  const files = rows.flatMap((row) => ('item' in row ? [row.item] : row.folder.inside))
  return [...new Map(files.map((item) => [item.entry.key, item])).values()]
}
