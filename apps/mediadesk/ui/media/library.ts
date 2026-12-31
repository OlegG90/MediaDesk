import { formatCodec } from '../shared/format'
import type { IconName } from '../shared/icons'
import type { Entry, Source } from '../shared/types'

/** A file as the list shows it: the entry with what follows from its name, its folder and the other files. */
export interface Item {
  entry: Entry
  source: Source
  /** The name without its extension. */
  title: string
  /** The extension in capitals. */
  ext: string
  /** Empty while it isn't known. */
  codec: string
  /** The source's name. */
  root: string
  /** The folders below the source. */
  dirs: string[]
  /** Where the file is, e.g. `Videos › Films`. */
  place: string
  /** What a search looks in: the name and the place, in small letters. */
  text: string
  /** Files of the same name and size in other sources: copies, as far as one can tell without reading them. */
  copies: Item[]
}

export type SortKey = 'name' | 'folder' | 'date' | 'size'

const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })

export const placeOf = (root: string, dirs: string[]): string => [root, ...dirs].join(' › ')

/** Whether a source is on this PC or on the network, in words and as an icon. */
export const kindOf = (source: Source): { label: string; icon: IconName } =>
  source.network ? { label: 'Network', icon: 'network' } : { label: 'Local', icon: 'drive' }

/** Whether the file has sound or a picture to read. */
export const isPlayable = ({ entry: { kind } }: Item): boolean => kind === 'video' || kind === 'audio'

export const isVideo = ({ kind }: Entry): boolean => kind === 'video'
export const isBook = ({ kind }: Entry): boolean => kind === 'book'

/** Whether the file holds something for its details. */
export const isReadable = (item: Item): boolean => isPlayable(item) || item.entry.kind === 'book'

export const isOffline = (source: Source): boolean => source.status.state === 'unavailable'

/** Splits a file name into its title and extension. */
export function splitName(name: string): { title: string; ext: string } {
  const match = /^(.+?)\.(fb2\.zip|[^.]+)$/i.exec(name)
  return match ? { title: match[1], ext: match[2].toUpperCase() } : { title: name, ext: '' }
}

/** The folder's own name at the end of a path. */
export const lastPart = (path: string): string => path.split(/[\\/]/).filter(Boolean).pop() ?? path

/** Each source's short name by its id: the one given to it or its folder's, or the whole path when two would look alike. */
export function sourceNames(sources: Source[]): Map<string, string> {
  const short = ({ name, path }: Source): string => name ?? lastPart(path)
  const times = new Map<string, number>()
  for (const source of sources) {
    const name = short(source).toLowerCase()
    times.set(name, (times.get(name) ?? 0) + 1)
  }
  return new Map(sources.map((s) => [s.id, times.get(short(s).toLowerCase()) === 1 ? short(s) : s.path]))
}

/** The entries as items; those of an unknown source are left out. */
export function buildItems(entries: Entry[], sources: Source[], names = sourceNames(sources)): Item[] {
  const byId = new Map(sources.map((source) => [source.id, source]))
  const items: Item[] = []
  const alike = new Map<string, Item[]>()
  for (const entry of entries) {
    const source = byId.get(entry.sourceId)
    if (!source) continue
    const { title, ext } = splitName(entry.name)
    const codec = entry.codec ? formatCodec(entry.codec) : ''
    const root = names.get(source.id) ?? source.path
    const dirs = entry.folder.split('/').filter(Boolean)
    const place = placeOf(root, dirs)
    const item: Item = {
      entry,
      source,
      title,
      ext,
      // `MP3 · MP3` says nothing more.
      codec: codec.toUpperCase().replaceAll('-', '') === ext ? '' : codec,
      root,
      dirs,
      place,
      text: `${entry.name} ${place} ${entry.words ?? ''}`.toLowerCase(),
      copies: [],
    }
    items.push(item)
    // Covers and the like are alike everywhere; that says nothing.
    if (entry.kind === 'other') continue
    const key = `${entry.size}/${entry.name.toLowerCase()}`
    const group = alike.get(key)
    if (group) group.push(item)
    else alike.set(key, [item])
  }
  for (const group of alike.values()) {
    if (group.length < 2) continue
    for (const item of group) {
      // One source may lie inside another: the same file then shows up twice.
      item.copies = group.filter((o) => o.source !== item.source && fullPath(o) !== fullPath(item))
    }
  }
  return items
}

function fullPath({ source, dirs, entry }: Item): string {
  const root = source.path.replaceAll('/', '\\').replace(/\\+$/, '')
  return [root, ...dirs, entry.name].join('\\').toLowerCase()
}

/** Each file once, though a source that lies inside another has it a second time. */
export const distinct = (items: Item[]): Item[] => [...new Map(items.map((item) => [fullPath(item), item])).values()]

/** The items with every word of `query` in their name, place or tags. */
export function searchItems(items: Item[], query: string): Item[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean)
  return words.length ? items.filter(({ text }) => words.every((word) => text.includes(word))) : items
}

export function sortItems(items: Item[], key: SortKey, ascending: boolean): Item[] {
  const byName = (a: Item, b: Item): number => collator.compare(a.title, b.title)
  const compare: Record<SortKey, (a: Item, b: Item) => number> = {
    name: byName,
    folder: (a, b) => collator.compare(a.place, b.place),
    date: (a, b) => a.entry.mtime - b.entry.mtime,
    size: (a, b) => a.entry.size - b.entry.size,
  }
  const sign = ascending ? 1 : -1
  return [...items].sort((a, b) => sign * compare[key](a, b) || byName(a, b))
}

/** Whether what has these folders above it is in the folder `at`, or below it. */
export const isInside = ({ dirs }: { dirs: string[] }, at: string[]): boolean => at.every((dir, i) => dirs[i] === dir)

/** The folders without files in the folder `at` of the source, itself included, each as its way down from the source. */
export const emptyIn = ({ empty }: Source, at: string[]): string[][] =>
  empty.map((folder) => folder.split('/')).filter((dirs) => isInside({ dirs }, at))

/** What the folder `at` holds, given the files in and below it, and the folders without any: its subfolders, each with all its files, and its own files. */
export function folderContents(items: Item[], at: string[], empty: string[][] = []): { folders: [string, Item[]][]; files: Item[] } {
  const folders = new Map<string, Item[]>()
  const files: Item[] = []
  for (const item of items) {
    const next = item.dirs[at.length]
    const folder = next === undefined ? files : folders.get(next)
    if (folder) folder.push(item)
    else folders.set(next, [item])
  }
  for (const { [at.length]: next } of empty) if (next !== undefined && !folders.has(next)) folders.set(next, [])
  return { folders: [...folders].sort(([a], [b]) => collator.compare(a, b)), files }
}

/** The different values among the items, in order. */
export function valuesOf(items: Item[], key: 'ext' | 'codec'): string[] {
  return [...new Set(items.map((item) => item[key]).filter(Boolean))].sort(collator.compare)
}
