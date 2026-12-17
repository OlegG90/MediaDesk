export interface StreamInfo {
  codecType: string
  codecName?: string
  width?: number
  height?: number
  channels?: number
  sampleRate?: number
  language?: string
}

/** One line about a track, e.g. `audio · aac · 6 ch · 48 kHz · eng`. */
export function streamText(stream: StreamInfo): string {
  const parts = [stream.codecType]
  if (stream.codecName) parts.push(stream.codecName)
  if (stream.codecType === 'video' && stream.width && stream.height) parts.push(`${stream.width}×${stream.height}`)
  if (stream.codecType === 'audio') {
    if (stream.channels) parts.push(`${stream.channels} ch`)
    if (stream.sampleRate) parts.push(`${Math.round(stream.sampleRate / 1000)} kHz`)
  }
  if (stream.language) parts.push(stream.language)
  return parts.join(' · ')
}
