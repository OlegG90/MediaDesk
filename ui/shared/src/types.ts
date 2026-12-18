export type MediaType = 'video' | 'music'

interface Status {
  state: 'unknown' | 'available' | 'unavailable'
  reason?: string
}

export interface Source {
  id: string
  path: string
  status: Status
  /** The folder is on another computer. */
  network: boolean
}

/** What a file is to its section: its media, a separate sound track or subtitles, or not media at all. */
export type FileKind = 'media' | 'audio' | 'subtitles' | 'other'

export interface Entry {
  key: string
  folder: string
  name: string
  size: number
  mtime: number
  sourceId: string
  kind: FileKind
  /** Left out until the file has been read, or when it has none. */
  codec?: string
}

/** The file the app was started with. */
export type AskedFile = { name: string } & (
  | { found: 'listed'; key: string }
  /** In none of the section's folders: adding this one lists it. */
  | { found: 'elsewhere'; folder: string }
  /** In a folder of the section, but the list leaves it out. */
  | { found: 'unlisted' }
  /** A folder it may be in didn't answer. */
  | { found: 'unknown' }
)

/** A file or a folder of a section, for the commands that copy and delete. */
export type Target = { kind: 'file'; key: string } | { kind: 'folder'; sourceId: string; folder: string }

/** A file's new name in a preview of renames. */
export interface Change {
  key: string
  folder: string
  oldName: string
  newName: string
  /** The new names of its sound tracks and subtitles. */
  beside: string[]
  /** Why it can't be applied. */
  conflict?: string
}

/** Renames to look at before they are applied. */
export interface Preview {
  id: number
  changes: Change[]
  /** The files there is no name for. */
  skipped: { name: string; why: string }[]
  /** How many files are named so already. */
  unchanged: number
}

/** What became of the renames. */
export interface Outcome {
  done: number
  /** What wasn't done, and why. */
  notes: string[]
}

export interface Action {
  id: string
  name: string
  command: string
  args: string
}
