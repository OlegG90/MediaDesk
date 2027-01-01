import { count } from './shared/format'

/** One thing that is wrong in a library, or has changed in it. */
export interface Finding {
  /** The book's title, or the name of the file or folder. */
  name: string
  /** Where it is or was, in the library and `/`-separated. */
  path: string
  text: string
  /** Its fix is what the user most likely wants. */
  ticked: boolean
  /** What its fix writes into the book. */
  changes: { what: string; old: string; new: string }[]
}

/** What can be done about a finding. */
export type Fix = 'repair' | 'cover' | 'gaps' | 'delete' | 'tags'

/** Findings of a group about which the same can be done. */
export interface Part {
  /** What they are, and what helps. */
  what: string
  fix: Fix | null
  findings: Finding[]
}

/** What came of a fix. */
export interface Fixed {
  kind: string
  fix: Fix
  done: number
  /** Those that were left as they were, with why. */
  left: { name: string; path: string; why: string }[]
  stopped: boolean
}

export interface Group {
  kind: string
  label: string
  what: string
  /** `null` for what is only said. */
  weight: 'error' | 'warning' | null
  parts: Part[]
}

export interface Report {
  books: number
  files: number
  /** What is wrong with the database itself. */
  damage: string | null
  /** Calibre changed the library meanwhile. */
  changed: boolean
  stopped: boolean
  /** Why it couldn't go on. */
  brokenOff: string | null
  groups: Group[]
}

/** A snapshot of a library, named by its time in seconds since 1970. */
export interface Snapshot {
  taken: number
  books: number
  files: number
}

/** What a check found, with what has changed since a snapshot. */
export interface Outcome {
  report: Report
  /** Those to compare with, the oldest first. */
  snapshots: Snapshot[]
  /** The one it is compared with. */
  since: number | null
  changes: Group[]
  /** The copy is of another library. */
  isAnother: boolean
  canKeep: boolean
  /** The snapshot that was made of this check. */
  kept: number | null
  /** What is left out of the report. */
  ignored: Group[]
  canIgnore: boolean
  /** The fixes that can be made. */
  fixes: Fix[]
  /** What they take away goes to the Recycle Bin. */
  hasBin: boolean
  /** What came of the last one. */
  fixed: Fixed | null
}

/** How far a check is. */
export interface Progress {
  /** The books and their files in the records, once they are read. */
  records: [number, number] | null
  /** The files and folders in the library, once they are listed. */
  disk: [number, number] | null
  reading: string
  read: number
  files: number
  bytes: number
  allBytes: number
  comparing: boolean
}

/** The day of a snapshot, e.g. `12 December 2026`. */
export const day = (taken: number): string =>
  new Date(taken * 1000).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' })

/** The day with the time, for when a day has several. */
export const moment = (taken: number): string =>
  `${day(taken)}, ${new Date(taken * 1000).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })}`

/** A path in the library as people read it. */
export const place = (path: string): string => path.split('/').join(' › ')

/** How many findings a group has. */
export const size = ({ parts }: Group): number => parts.reduce((all, { findings }) => all + findings.length, 0)

/** How many findings of a weight the groups have. */
export const sum = (groups: Group[], weight: Group['weight']): number =>
  groups.filter((group) => group.weight === weight).reduce((all, group) => all + size(group), 0)

/** `5 errors and 31 warnings`, or that there is nothing. */
export function weighed(groups: Group[]): string {
  const [errors, warnings] = [sum(groups, 'error'), sum(groups, 'warning')]
  const parts = [errors && count(errors, 'error'), warnings && count(warnings, 'warning')].filter(Boolean)
  return parts.join(' and ') || 'nothing wrong'
}

/** What the page says first. */
export function summary({ books, files, damage, groups, stopped, brokenOff }: Report): string {
  const were = books + files === 1 ? 'was' : 'were'
  const database = damage === null ? 'the database is whole' : 'the database isn’t whole'
  const found = weighed(groups)
  const end = found === 'nothing wrong' ? (stopped || brokenOff ? 'Nothing wrong was found so far.' : 'Nothing wrong was found.') : `${found}.`
  return `The check changed nothing. ${count(books, 'book')} and ${count(files, 'file')} ${were} checked; ${database}. ${end}`
}

/** What the page says first after a fix. */
export function remains({ report, canKeep, fixed }: Outcome): string {
  const rest = weighed(report.groups)
  const left = rest === 'nothing wrong' ? 'Nothing wrong is left.' : `Left: ${rest}.`
  return canKeep && fixed?.done ? `${left} Save a snapshot when you are done, or the next check calls these files changed.` : left
}

/** What the card of a library says of its last check. */
export function brief({ report, changes }: Outcome): string {
  const { groups, damage, stopped, brokenOff } = report
  const gone = sum(changes, 'error')
  const parts = [
    stopped ? 'the check was stopped' : brokenOff ? 'the check broke off' : '',
    damage === null ? '' : 'the database isn’t whole',
    weighed(groups) + (stopped || brokenOff ? ' so far' : ''),
    gone ? `${count(gone, 'file')} gone since the snapshot` : '',
  ]
  return parts.filter(Boolean).join('; ')
}

export interface Step {
  label: string
  note: string
  state: 'done' | 'now' | 'later'
}

/** The steps of a check, with what is known of each. */
export function steps({ records, disk, read, files, reading, comparing }: Progress): Step[] {
  const state = (done: boolean, now: boolean): Step['state'] => (done ? 'done' : now ? 'now' : 'later')
  return [
    {
      label: 'Records in metadata.db',
      note: records ? `${count(records[0], 'book')}, ${count(records[1], 'file')}` : '',
      state: state(!!records, true),
    },
    {
      label: 'Files in the folder',
      note: disk ? `${count(disk[0], 'file')}, ${count(disk[1], 'folder')}` : '',
      state: state(!!disk, !!records),
    },
    {
      label: 'Reading the books',
      note: disk && files ? `${read.toLocaleString('en')} of ${files.toLocaleString('en')}${comparing ? '' : ` · ${place(reading)}`}` : '',
      state: state(comparing, !!disk),
    },
    { label: 'Comparing what was found', note: '', state: state(false, comparing) },
  ]
}

/** How much of the reading, or of a fix, is done, from 0 to 1. */
export function done({ bytes, allBytes, comparing, read, files }: Progress, isFix = false): number {
  if (isFix) return files ? read / files : 0
  return comparing ? 1 : allBytes ? Math.min(bytes / allBytes, 1) : 0
}
