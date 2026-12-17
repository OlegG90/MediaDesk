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
}

export interface Entry {
  key: string
  folder: string
  name: string
  size: number
  mtime: number
  mediaType: MediaType
  sourceId: string
}

export interface Action {
  id: string
  name: string
  mediaType: MediaType
  command: string
  args: string
}
