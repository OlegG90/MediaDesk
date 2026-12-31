import { count, files } from '../shared/format'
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

/** `15 videos`, or `3 files` when they are of several kinds. */
export function counted(entries: Entry[]): string {
  const { length } = entries
  const [kind, ...others] = new Set(entries.map((entry) => entry.kind))
  return !others.length && (kind === 'video' || kind === 'book') ? count(length, kind) : files(length)
}

/** What a dialog is about, in words. */
export const titleOf = ({ what, entries, many }: Subject): string => (many ? `${counted(entries)} in ${what}` : what)

/** The files that a tool for videos leaves out, and why. */
export function leftOut(others: Entry[]): [string, string][] {
  const line = (left: Entry[], one: string, several: string): [string, string][] => {
    if (!left.length) return []
    return left.length === 1 ? [[left[0].name, `Left out: ${one}`]] : [[`${left.length} other files`, `Left out: ${several}`]]
  }
  return [
    ...line(others.filter(({ kind }) => kind === 'video'), 'its format isn’t supported', 'their formats aren’t supported'),
    ...line(others.filter(({ kind }) => kind !== 'video'), 'it isn’t a video', 'they aren’t videos'),
  ]
}
