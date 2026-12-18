import { formatDuration, type Details, type Entry } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'
import { formatBitRate, pictureRows, trackLine, type StreamInfo } from './stream'

interface VideoInfo {
  container?: string
  durationSecs?: number
  bitRate?: number
  streams: StreamInfo[]
}

/** Containers by ffprobe's names for them. */
const CONTAINERS: Record<string, string> = {
  matroska: 'Matroska',
  mov: 'MPEG-4',
  avi: 'AVI',
  mpegts: 'MPEG transport stream',
  mpeg: 'MPEG program stream',
  asf: 'Windows Media',
  flv: 'Flash Video',
  ogg: 'Ogg',
}

/** A video's picture, sound tracks and subtitles. */
export async function videoDetails(entry: Entry): Promise<Details> {
  const info = await invoke<VideoInfo>('plugin:video|video_info', { key: entry.key })
  const { container, durationSecs: secs, bitRate } = info
  const of = (type: string) => info.streams.filter(({ codecType }) => codecType === type)
  const file: [string, string][] = []
  if (container) file.push(['Container', CONTAINERS[container] ?? container])
  if (bitRate) file.push(['Bitrate', `${formatBitRate(bitRate)} overall`])
  const attached = of('attachment').length
  // Fonts for the subtitles, mostly.
  if (attached) file.push(['Attached', attached === 1 ? '1 file' : `${attached} files`])
  return {
    summary: secs == null ? undefined : formatDuration(secs),
    groups: [
      ...of('video').map((stream) => ({ title: 'Video', rows: pictureRows(stream, secs, entry.size) })),
      { title: 'Audio', tracks: of('audio').map((stream) => trackLine(stream, secs)) },
      { title: 'Subtitles', tracks: of('subtitle').map((stream) => trackLine(stream, secs)) },
    ],
    file,
  }
}
