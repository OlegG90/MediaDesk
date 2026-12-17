import { formatDuration, type Details, type Entry } from '@mediahub/ui-shared'
import { musicInfo } from './info'

/** A track's tags, encoding and lyrics. */
export async function musicDetails(entry: Entry): Promise<Details> {
  const info = await musicInfo(entry)
  const rows: [string, string][] = []
  if (info.title) rows.push(['Title', info.title])
  if (info.artist) rows.push(['Artist', info.artist])
  if (info.album) rows.push(['Album', info.album])
  if (info.track != null) rows.push(['Track', String(info.track)])
  if (info.codec) rows.push(['Codec', info.codec])
  if (info.durationSecs != null) rows.push(['Duration', formatDuration(info.durationSecs)])
  if (info.sampleRate != null) rows.push(['Rate', `${info.sampleRate} Hz`])
  if (info.channels != null) rows.push(['Channels', String(info.channels)])
  if (info.bitRate != null) rows.push(['Bitrate', `${info.bitRate} kbps`])
  return { rows, text: info.lyrics }
}
