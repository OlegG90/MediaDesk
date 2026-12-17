import type { Entry } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'

export interface MusicInfo {
  title?: string
  artist?: string
  album?: string
  track?: number
  lyrics?: string
  codec?: string
  durationSecs?: number
  sampleRate?: number
  channels?: number
  bitRate?: number
}

/** The file's tags and encoding. */
export function musicInfo(entry: Entry): Promise<MusicInfo> {
  return invoke<MusicInfo>('plugin:music|music_info', { key: entry.key })
}
