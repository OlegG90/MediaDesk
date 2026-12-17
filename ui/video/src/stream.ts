import { formatCodec } from '@mediahub/ui-shared/format'

export interface StreamInfo {
  codecType: string
  codecName?: string
  width?: number
  height?: number
  channels?: number
  sampleRate?: number
  language?: string
}

const LABELS: Record<string, string> = { video: 'Video', audio: 'Audio', subtitle: 'Subtitles' }

/** A track as a row of the details, e.g. `Audio`, `AAC, 6 ch, 48 kHz, eng`. */
export function streamRow(stream: StreamInfo): [string, string] {
  const parts: string[] = []
  if (stream.codecName) parts.push(formatCodec(stream.codecName))
  if (stream.codecType === 'video' && stream.width && stream.height) parts.push(`${stream.width}×${stream.height}`)
  if (stream.codecType === 'audio') {
    if (stream.channels) parts.push(`${stream.channels} ch`)
    if (stream.sampleRate) parts.push(`${stream.sampleRate / 1000} kHz`)
  }
  if (stream.language) parts.push(stream.language)
  return [LABELS[stream.codecType] ?? stream.codecType, parts.join(', ') || 'Unknown']
}
