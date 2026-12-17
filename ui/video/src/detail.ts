import { formatDuration, type Details, type Entry } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'
import { streamRow, type StreamInfo } from './stream'

interface VideoInfo {
  container?: string
  durationSecs?: number
  bitRate?: number
  streams: StreamInfo[]
}

/** A video's container, length and tracks. */
export async function videoDetails(entry: Entry): Promise<Details> {
  const info = await invoke<VideoInfo>('plugin:video|video_info', { key: entry.key })
  const rows: [string, string][] = []
  if (info.container) rows.push(['Container', info.container])
  if (info.durationSecs != null) rows.push(['Duration', formatDuration(info.durationSecs)])
  if (info.bitRate != null) rows.push(['Bitrate', `${Math.round(info.bitRate / 1000)} kbps`])
  rows.push(...info.streams.map(streamRow))
  return { rows }
}
