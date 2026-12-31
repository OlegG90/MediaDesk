import { invoke } from '@tauri-apps/api/core'
import { formatBitRate, formatDuration, formatSampleRate } from '../shared/format'
import type { Entry } from '../shared/types'
import type { Details, Group } from './details'
import { pictureRows, trackLine, type StreamInfo } from './stream'
import type { VideoFile } from './tracks'
import { bookTags, type BookInfo } from './books'
import { soundTags, TagsView, type Tags, type TagsOptions } from './tags'

/** What ffprobe tells of a file. */
interface TrackInfo {
  container?: string
  durationSecs?: number
  bitRate?: number
  streams: StreamInfo[]
}

/** What a sound file tells of itself. */
interface AudioInfo extends Tags {
  codec?: string
  durationSecs?: number
  sampleRate?: number
  channels?: number
  bitRate?: number
}

type Info = ({ type: 'tracks' } & TrackInfo) | ({ type: 'tagged' } & AudioInfo) | ({ type: 'book' } & BookInfo)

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

const CHANNELS: Record<number, string> = { 1: 'Mono', 2: 'Stereo', 6: '5.1', 8: '7.1' }

/** The picture, sound tracks and subtitles of a video. */
export async function readTracks(entry: Entry): Promise<VideoFile> {
  const info = await invoke<Info>('file_details', { key: entry.key })
  const streams = info.type === 'tracks' ? info.streams : []
  const tracks = streams.filter(({ codecType }) => codecType === 'audio' || codecType === 'subtitle')
  const pictures = streams.filter(({ codecType }) => codecType === 'video')
  return { entry, tracks, pictures, secs: info.type === 'tracks' ? info.durationSecs : undefined }
}

/** What the file holds; `tags` hears how saving its tags went. */
export async function fileDetails(entry: Entry, tags: TagsOptions): Promise<Details> {
  const info = await invoke<Info>('file_details', { key: entry.key })
  if (info.type === 'book') return bookDetails(entry, info, tags)
  return info.type === 'tagged' ? soundDetails(entry, info, tags) : trackDetails(entry, info)
}

/** A sound file's tags, sound and lyrics. */
function soundDetails(entry: Entry, info: AudioInfo, tags: TagsOptions): Details {
  const { codec, durationSecs, sampleRate, channels, bitRate, lyrics } = info
  const sound: [string, string][] = []
  if (codec) sound.push(['Codec', codec])
  if (sampleRate != null) sound.push(['Rate', formatSampleRate(sampleRate)])
  if (channels != null) sound.push(['Channels', CHANNELS[channels] ?? String(channels)])
  if (bitRate != null) sound.push(['Bitrate', formatBitRate(bitRate * 1000)])
  return {
    summary: durationSecs == null ? undefined : formatDuration(durationSecs),
    tags: new TagsView(entry, soundTags(entry.key, info), tags),
    groups: [
      ...(sound.length ? [{ title: 'Sound', rows: sound }] : []),
      { title: 'Lyrics', text: lyrics ?? '' },
    ],
  }
}

/** A book's tags, description and format. */
function bookDetails(entry: Entry, info: BookInfo, tags: TagsOptions): Details {
  const { description, format } = info
  return {
    tags: new TagsView(entry, bookTags(entry, info), tags),
    groups: [{ title: 'Description', text: description }],
    file: [['Format', info.protected ? `${format}, protected with DRM` : format]],
  }
}

/** The picture, sound tracks and subtitles in a file. */
function trackDetails(entry: Entry, info: TrackInfo): Details {
  const { container, durationSecs: secs, bitRate } = info
  const of = (type: string) => info.streams.filter(({ codecType }) => codecType === type)
  const file: [string, string][] = []
  if (container) file.push(['Container', CONTAINERS[container] ?? container])
  if (bitRate) file.push(['Bitrate', `${formatBitRate(bitRate)} overall`])
  const attached = of('attachment').length
  // Fonts for the subtitles, mostly.
  if (attached) file.push(['Attached', attached === 1 ? '1 file' : `${attached} files`])
  const groups: Group[] = [
    ...of('video').map((stream) => ({ title: 'Video', rows: pictureRows(stream, secs, entry.size) })),
    { title: 'Audio', tracks: of('audio').map((stream) => trackLine(stream, secs)) },
    { title: 'Subtitles', tracks: of('subtitle').map((stream) => trackLine(stream, secs)) },
  ]
  return {
    summary: secs == null ? undefined : formatDuration(secs),
    // A sound track has none of the rest, and that says nothing.
    groups: entry.kind === 'video' ? groups : groups.filter((group) => !('tracks' in group) || group.tracks.length),
    file,
  }
}
