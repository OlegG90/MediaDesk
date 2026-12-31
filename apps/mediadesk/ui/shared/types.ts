interface Status {
  state: 'unknown' | 'available' | 'unavailable'
  reason?: string
  /** The network folder wants a name and password. */
  signIn?: boolean
}

export interface Source {
  id: string
  path: string
  /** What the user calls it, when that isn't the folder's own name. */
  name?: string
  status: Status
  /** The folder is on another computer. */
  network: boolean
  /** The folders in it without files, `/`-separated. */
  empty: string[]
}

/** What a file is; `other` is not media at all. */
export type FileKind = 'video' | 'audio' | 'subtitles' | 'book' | 'other'

export interface Entry {
  key: string
  folder: string
  name: string
  size: number
  mtime: number
  sourceId: string
  kind: FileKind
  /** Its tags can be read and written. */
  tags: boolean
  /** Left out until the file has been read, or when it has none. */
  codec?: string
  /** The title, artist and album in its tags, once they were read. */
  words?: string
}

/** The file the app was started with. */
export type AskedFile = { name: string } & (
  | { found: 'listed'; key: string }
  /** In none of the added folders: adding this one lists it. */
  | { found: 'elsewhere'; folder: string }
  /** In an added folder, but the list leaves it out. */
  | { found: 'unlisted' }
  /** A folder it may be in didn't answer. */
  | { found: 'unknown' }
)

/** A file or a folder of the library, for the commands that copy, move and delete. */
export type Target = { kind: 'file'; key: string } | { kind: 'folder'; sourceId: string; folder: string }

/** A file's new name and tags in a preview of changes. */
export interface Change {
  key: string
  folder: string
  oldName: string
  newName: string
  /** The tag fields that change. */
  tags: { field: string; old: string; new: string }[]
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
  /** The kinds of files whose menu it is in; left out for any. */
  kinds?: FileKind[]
}
