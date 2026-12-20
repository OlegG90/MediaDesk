import type { Entry } from '../shared/types'
import { isText, sizeOf, type StreamInfo } from './stream'

/** A video with what was read of it. */
export interface VideoFile {
  entry: Entry
  /** Its sound tracks and subtitles. */
  tracks: StreamInfo[]
  secs?: number
}

/** Files with the same tracks, for which the choice is made once. */
export interface TrackGroup {
  files: VideoFile[]
  /** The tracks of each, with the size they have on average. */
  tracks: StreamInfo[]
  /** Which of `tracks` are to stay. */
  kept: boolean[]
}

/** What the choice comes to. */
export interface Plan {
  /** The files that lose something, with the numbers of the tracks they lose. */
  files: { entry: Entry; without: number[] }[]
  /** How many tracks are left out, each counted once for its group. */
  tracks: number
  /** The bytes of those files, and about what the new ones take. */
  before: number
  after: number
  /** Some track that isn't text doesn't say how big it is. */
  unsure: boolean
  /** A file that had sound loses all of it. */
  silent: boolean
}

/** What makes a track the same as one in another file. */
const looks = ({ codecType, codecName, profile, channels, channelLayout, language, title, marks }: StreamInfo): unknown[] => [
  codecType, codecName, profile, channels, channelLayout, language, title, marks,
]

/** Puts the files with the same tracks together, the biggest group first. */
export function groupFiles(files: VideoFile[]): TrackGroup[] {
  const groups = new Map<string, VideoFile[]>()
  for (const file of files) {
    const key = JSON.stringify(file.tracks.map(looks))
    groups.set(key, [...(groups.get(key) ?? []), file])
  }
  return [...groups.values()]
    .sort((a, b) => b.length - a.length)
    .map((files) => {
      const tracks = files[0].tracks.map((track, i) => ({ ...track, sizeBytes: average(files, i) }))
      return { files, tracks, kept: tracks.map(() => true) }
    })
}

/** What the track takes in one of the files, when all of them say it. */
function average(files: VideoFile[], track: number): number | undefined {
  const sizes = files.map(({ tracks, secs }) => sizeOf(tracks[track], secs) ?? NaN)
  const sum = sizes.reduce((sum, size) => sum + size, 0)
  return Number.isNaN(sum) ? undefined : sum / files.length
}

/** What the choice comes to for all the files. */
export function planOf(groups: TrackGroup[]): Plan {
  const plan: Plan = { files: [], tracks: 0, before: 0, after: 0, unsure: false, silent: false }
  for (const { files, tracks, kept } of groups) {
    const gone = tracks.flatMap((_, i) => (kept[i] ? [] : [i]))
    if (!gone.length) continue
    plan.tracks += gone.length
    const sound = tracks.flatMap(({ codecType }, i) => (codecType === 'audio' ? [i] : []))
    plan.silent ||= sound.length > 0 && sound.every((i) => !kept[i])
    for (const { entry, tracks, secs } of files) {
      const sizes = gone.map((i) => sizeOf(tracks[i], secs) ?? (isText(tracks[i]) ? 0 : undefined))
      plan.files.push({ entry, without: gone.map((i) => tracks[i].index) })
      plan.before += entry.size
      plan.after += Math.max(0, entry.size - sizes.reduce<number>((sum, size) => sum + (size ?? 0), 0))
      plan.unsure ||= sizes.includes(undefined)
    }
  }
  return plan
}
