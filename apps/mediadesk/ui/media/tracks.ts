import type { Entry } from '../shared/types'
import { isText, sizeOf, type StreamInfo } from './stream'

/** A video with what was read of it. */
export interface VideoFile {
  entry: Entry
  /** Its sound tracks and subtitles. */
  tracks: StreamInfo[]
  /** Its pictures: mostly one. */
  pictures: StreamInfo[]
  secs?: number
}

/** Files with the same tracks, for which the choice is made once. */
export interface TrackGroup {
  files: VideoFile[]
  /** The tracks of each, with the size they have on average. */
  tracks: StreamInfo[]
  /** What is to become of each of `tracks`. */
  choices: Choice[]
}

/** What the user chose for a track. */
export interface Choice {
  kept: boolean
  name: string
  /** Its code in the file, `und` for none. */
  language: string
  default: boolean
  forced: boolean
}

/** What is different about a track that stays, by its number in the file. */
export type Change = { index: number } & Partial<Omit<Choice, 'kept'>>

/** What the choice comes to. */
export interface Plan {
  /** The files for which something is different: the numbers of the tracks they lose, and the changes to others. */
  files: { entry: Entry; without: number[]; changes: Change[]; inFile: boolean }[]
  /** How many of them are changed themselves; the others get new files. */
  edited: number
  /** The bytes of those others, and about what the new files take. */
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

/** The end of a file's name, e.g. `mkv`. */
export const extension = (name: string): string => name.slice(name.lastIndexOf('.') + 1).toLowerCase()
const isMp4 = (name: string): boolean => ['mp4', 'm4v', 'mov'].includes(extension(name))
/** Whether it is a file that MKVToolNix can change. */
export const isMatroska = (name: string): boolean => ['mkv', 'webm'].includes(extension(name))

/** What a track can be given. */
interface Abilities {
  name: boolean
  language: boolean
  default: boolean
  forced: boolean
  /** Without a default track, the first one becomes it. */
  mustHaveDefault: boolean
}

/** What a track of this file can be given. */
export function abilities(name: string, { codecType }: StreamInfo): Abilities {
  const [avi, mov] = [extension(name) === 'avi', extension(name) === 'mov']
  return {
    name: !avi || codecType === 'audio',
    // MOV has codes only for some, and other ones.
    language: !avi && !mov,
    default: !avi,
    forced: !avi && !mov,
    mustHaveDefault: isMp4(name),
  }
}

/** The track as it is in the file. */
const asItIs = ({ title = '', language = 'und', marks }: StreamInfo): Choice => ({
  kept: true, name: title, language, default: marks.includes('Default'), forced: marks.includes('Forced'),
})

/** What the choice changes about the track, if anything. */
export function changeOf(track: StreamInfo, choice: Choice): Omit<Change, 'index'> | undefined {
  const now = { ...asItIs(track), kept: choice.kept }
  const wanted = { ...choice, name: choice.name.trim() }
  const different = Object.entries(wanted).filter(([key, value]) => value !== now[key as keyof Choice])
  return different.length ? Object.fromEntries(different) : undefined
}

/** The track as the choice would have it. */
export function chosen(track: StreamInfo, choice: Choice): StreamInfo {
  const others = track.marks.filter((mark) => mark !== 'Default' && mark !== 'Forced')
  const marks = [...(choice.default ? ['Default'] : []), ...(choice.forced ? ['Forced'] : []), ...others]
  return { ...track, title: choice.name.trim(), language: choice.language, marks }
}

/** Marks a track as the default one, which the others of its kind are no more, or takes the mark off. */
export function setDefault({ tracks, choices }: TrackGroup, track: number, on: boolean): void {
  if (on) tracks.forEach(({ codecType }, i) => codecType === tracks[track].codecType && (choices[i].default = false))
  choices[track].default = on
}

/** The choices as they will come out: where a kind has to have a default track, the first that stays is it for want of another. */
export function settled({ files, tracks, choices }: TrackGroup): Choice[] {
  const result = choices.map((choice) => ({ ...choice }))
  for (const kind of ['audio', 'subtitle']) {
    const stay = result.filter((choice, i) => choice.kept && tracks[i].codecType === kind)
    const first = tracks.find(({ codecType }) => codecType === kind)
    const mustHave = first && abilities(files[0].entry.name, first).mustHaveDefault
    if (mustHave && stay.length && !stay.some((choice) => choice.default)) stay[0].default = true
  }
  return result
}

/** Puts the files with the same tracks together, the biggest group first. */
export function groupFiles(files: VideoFile[]): TrackGroup[] {
  const groups = new Map<string, VideoFile[]>()
  for (const file of files) {
    const key = JSON.stringify([file.tracks.map(looks), file.tracks.map((track) => abilities(file.entry.name, track))])
    groups.set(key, [...(groups.get(key) ?? []), file])
  }
  return [...groups.values()]
    .sort((a, b) => b.length - a.length)
    .map((files) => {
      const tracks = files[0].tracks.map((track, i) => ({ ...track, sizeBytes: average(files, i) }))
      return { files, tracks, choices: tracks.map(asItIs) }
    })
}

/** What the track takes in one of the files, when all of them say it. */
function average(files: VideoFile[], track: number): number | undefined {
  const sizes = files.map(({ tracks, secs }) => sizeOf(tracks[track], secs) ?? NaN)
  const sum = sizes.reduce((sum, size) => sum + size, 0)
  return Number.isNaN(sum) ? undefined : sum / files.length
}

/** What the choice comes to for all the files. `editable` has the keys of those that can be changed themselves. */
export function planOf(groups: TrackGroup[], editable: string[] = []): Plan {
  const plan: Plan = { files: [], edited: 0, before: 0, after: 0, unsure: false, silent: false }
  for (const group of groups) {
    const { files, tracks } = group
    const choices = settled(group)
    const gone = tracks.flatMap((_, i) => (choices[i].kept ? [] : [i]))
    const changed = tracks.flatMap((track, i) => {
      const change = choices[i].kept && changeOf(track, choices[i])
      return change ? [{ i, change }] : []
    })
    if (!gone.length && !changed.length) continue
    const sound = tracks.flatMap(({ codecType }, i) => (codecType === 'audio' ? [i] : []))
    plan.silent ||= sound.length > 0 && sound.every((i) => !choices[i].kept)
    for (const { entry, tracks, secs } of files) {
      const inFile = !gone.length && editable.includes(entry.key)
      const changes = changed.map(({ i, change }) => ({ index: tracks[i].index, ...change }))
      plan.files.push({ entry, without: gone.map((i) => tracks[i].index), changes, inFile })
      if (inFile) {
        plan.edited++
        continue
      }
      const sizes = gone.map((i) => sizeOf(tracks[i], secs) ?? (isText(tracks[i]) ? 0 : undefined))
      plan.before += entry.size
      plan.after += Math.max(0, entry.size - sizes.reduce<number>((sum, size) => sum + (size ?? 0), 0))
      plan.unsure ||= sizes.includes(undefined)
    }
  }
  return plan
}
