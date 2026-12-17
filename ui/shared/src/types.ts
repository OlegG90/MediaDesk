export type MediaType = 'video' | 'music' | 'books'

interface Status {
  state: 'unknown' | 'available' | 'unavailable'
  reason?: string
}

export interface Source {
  id: string
  mediaType: MediaType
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
  mediaType: MediaType
  sourceId: string
  kind: FileKind
  /** Left out until the file has been read, or when it has none. */
  codec?: string
}

export interface Action {
  id: string
  name: string
  mediaType: MediaType
  command: string
  args: string
}
