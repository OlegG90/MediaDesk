import type { Entry } from '../shared/types'

/** What a tool or a check is opened for. */
export interface Subject {
  /** The name of the file or the folder, or `the selection`. */
  what: string
  /** The files it works on. */
  entries: Entry[]
  /** They come from a folder or a selection, though it may have but one. */
  many: boolean
  /** The files beside them that it isn't for. */
  others: Entry[]
}

const NOUNS: Partial<Record<Entry['kind'], string>> = { video: 'video', book: 'book' }

/** `15 videos`, or `3 files` when they are of several kinds. */
export function counted(entries: Entry[]): string {
  const [first, ...rest] = new Set(entries.map(({ kind }) => kind))
  const noun = (!rest.length && first && NOUNS[first]) || 'file'
  return `${entries.length} ${noun}${entries.length === 1 ? '' : 's'}`
}

/** What a dialog is about, in words. */
export const titleOf = ({ what, entries, many }: Subject): string => (many ? `${counted(entries)} in ${what}` : what)

/** The files that a tool for videos leaves out, and why. */
export function leftOut(others: Entry[]): [string, string][] {
  const line = (files: Entry[], one: string, several: string): [string, string][] => {
    if (!files.length) return []
    return files.length === 1 ? [[files[0].name, `Left out: ${one}`]] : [[`${files.length} other files`, `Left out: ${several}`]]
  }
  return [
    ...line(others.filter(({ kind }) => kind === 'video'), 'its format isn’t supported', 'their formats aren’t supported'),
    ...line(others.filter(({ kind }) => kind !== 'video'), 'it isn’t a video', 'they aren’t videos'),
  ]
}
