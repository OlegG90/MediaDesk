import { formatBitRate, formatDuration, formatSampleRate, type Details, type Entry } from '@mediahub/ui-shared'
import { musicInfo } from './info'

/** A track's tags, sound and lyrics. */
export async function musicDetails(entry: Entry): Promise<Details> {
  const info = await musicInfo(entry)
  const tags: [string, string][] = []
  if (info.title) tags.push(['Title', info.title])
  if (info.artist) tags.push(['Artist', info.artist])
  if (info.album) tags.push(['Album', info.album])
  if (info.track != null) tags.push(['Track', String(info.track)])
  const sound: [string, string][] = []
  if (info.codec) sound.push(['Codec', info.codec])
  if (info.sampleRate != null) sound.push(['Rate', formatSampleRate(info.sampleRate)])
  if (info.channels != null) sound.push(['Channels', String(info.channels)])
  if (info.bitRate != null) sound.push(['Bitrate', formatBitRate(info.bitRate * 1000)])
  return {
    summary: info.durationSecs == null ? undefined : formatDuration(info.durationSecs),
    groups: [
      { title: 'Tags', rows: tags },
      { title: 'Sound', rows: sound },
    ].filter(({ rows }) => rows.length),
    text: info.lyrics,
  }
}
