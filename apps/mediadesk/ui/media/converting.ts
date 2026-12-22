import { formatBitRate, formatCodec, formatSize } from '../shared/format'
import { isText, sizeOf, soundCodec, type StreamInfo } from './stream'
import { extension, type VideoFile } from './tracks'

/** The sizes a picture can be given, by their lines: the long and the short side. */
const SIZES = { 1080: [1920, 1080], 720: [1280, 720], 480: [854, 480] } as const
export type Lines = keyof typeof SIZES
const LINES: Lines[] = [1080, 720, 480]

/** What the user chose for all the files. */
export interface Choice {
  /** `null` keeps the size of the picture. */
  lines: Lines | null
  codec: 'hevc' | 'h264'
  quality: 'small' | 'even' | 'fine'
  /** Whether heavy sound is compressed. */
  compress: boolean
  /** The graphics chip encodes, and not the processor. */
  chip: boolean
}

/** A file that will be made anew. */
export interface Job {
  file: VideoFile
  options: { lines: Lines | null; codec: Choice['codec']; quality: Choice['quality']; chip: number | null; sound: number[] }
  /** The sizes of the picture, e.g. `1920×1080`; the same twice when it keeps its size. */
  from: string
  to: string
  /** About how many bytes the new file takes. */
  after: number
  /** What the work needs beside it for a while. */
  extra: number
}

/** A file that stays as it is, and why. */
export interface Left {
  file: VideoFile
  why: string
  /** Another choice would make it smaller. */
  hardly: boolean
}

export interface Plan {
  jobs: Job[]
  left: Left[]
  /** The bytes of the files to be made anew, and about what the new ones take. */
  before: number
  after: number
  /** The space needed while they are made. */
  room: number
}

/** What an estimate has to stay under, as a part of the original, for the work to be worth it. */
const WORTH = 0.95

/** Newer kinds of video keep as much with fewer bits, and older ones need more of them. */
const THRIFT: Record<string, number> = {
  hevc: 1.6, av1: 1.6, vp9: 1.6, h264: 1, vc1: 0.8, mpeg4: 0.6, msmpeg4v3: 0.5, mpeg2video: 0.5, mpeg1video: 0.4,
}
const isThrifty = ({ codecName = '' }: StreamInfo): boolean => (THRIFT[codecName] ?? 0) > 1

// Measured on films: what x265 makes of 1080p at 24 frames, out of H.264 with these bits a second.
const TYPICAL = 2_000_000
const TYPICAL_SOURCE = 6_000_000
/** How much more the graphics chip needs to look about the same. */
const CHIP = 1.8
const QUALITY = { small: 0.7, even: 1, fine: 1.4 }
const CODEC = { hevc: 1, h264: 1.5 }

const area = ([width, height]: readonly number[]): number => width * height

/** How the bits grow with the picture and its frames: not as fast as those do. */
function scale(size: readonly number[], rate = ''): number {
  const [frames, secs = 1] = rate.split('/').map(Number)
  const fps = frames > 0 && secs > 0 ? Math.min(frames / secs, 120) : 24
  return (area(size) / area(SIZES[1080])) ** 0.75 * (fps / 24) ** 0.5
}

/** About how many bits a second the new picture takes; what was poor already needs fewer. */
function bitsOf(picture: StreamInfo, now: number, from: readonly number[], to: readonly number[], choice: Choice): number {
  const worth = (now * (THRIFT[picture.codecName ?? ''] ?? 1)) / (TYPICAL_SOURCE * scale(from, picture.frameRate))
  const detail = Math.min(2, Math.max(0.3, worth ** 0.5))
  const wanted = TYPICAL * scale(to, picture.frameRate) * detail * QUALITY[choice.quality] * CODEC[choice.codec] * (choice.chip ? CHIP : 1)
  return Math.min(wanted, now)
}

/** The picture's size in this many lines, or nothing when it isn't bigger than that. */
function fit(width: number, height: number, lines: Lines): [number, number] | undefined {
  const [long, short] = SIZES[lines]
  const by = Math.min(long / Math.max(width, height), short / Math.min(width, height))
  // As ffmpeg rounds it.
  const even = (side: number): number => Math.max(2, Math.round((side * by) / 2) * 2)
  return by < 1 ? [even(width), even(height)] : undefined
}

const sized = ([width, height]: readonly number[]): string => `${width}×${height}`

const isHdr = ({ transfer, dolbyVision }: StreamInfo): boolean =>
  transfer === 'smpte2084' || transfer === 'arib-std-b67' || dolbyVision !== undefined

/** The bits a second that a track of so many channels is compressed to. */
const soundBits = (channels = 2): number => (channels === 1 ? 128_000 : channels === 2 ? 256_000 : 640_000)

const isLossless = ({ codecName = '', profile = '' }: StreamInfo): boolean =>
  ['truehd', 'mlp', 'flac', 'alac'].includes(codecName) || codecName.startsWith('pcm_') || profile.startsWith('DTS-HD MA')

/** What a track takes; where the file doesn't say, what such a one mostly does. */
function takes(track: StreamInfo, secs: number): number {
  const known = sizeOf(track, secs)
  if (known !== undefined) return known
  if (track.codecType !== 'audio') return isText(track) ? 0 : secs * 4_000
  const { channels = 2, sampleRate = 48_000 } = track
  // About half of what the bare sound would take.
  return ((isHeavy(track) ? channels * sampleRate * 12 : channels * 64_000) * secs) / 8
}

const isHeavy = (track: StreamInfo): boolean =>
  track.codecType === 'audio' && (isLossless(track) || !!track.profile?.startsWith('DTS-HD'))

/** The sound tracks of a file that are worth compressing. */
function heavy({ tracks, secs = 0 }: VideoFile): StreamInfo[] {
  return tracks.filter((track) => isHeavy(track) && takes(track, secs) > ((soundBits(track.channels) * secs) / 8) * 1.2)
}

/** The size of a file's picture, when the file can be made anew at all. */
function pictureOf({ pictures, secs }: VideoFile): { picture: StreamInfo; size: [number, number] } | string {
  const [picture] = pictures
  if (!picture) return 'it has no picture'
  if (pictures.length > 1) return 'it has more than one picture'
  if (isHdr(picture)) return 'HDR can’t be converted yet'
  if (!picture.width || !picture.height || !secs) return 'the size or length of its picture isn’t known'
  return { picture, size: [picture.width, picture.height] }
}

/** A size to choose, with what it comes to for the picture; for several files, the biggest one. */
export function resolutions(files: VideoFile[]): { lines: Lines | null; note: string }[] {
  const sizes = files.map(pictureOf).flatMap((one) => (typeof one === 'string' ? [] : [one.size]))
  const [biggest] = [...sizes].sort((a, b) => area(b) - area(a))
  if (!biggest) return [{ lines: null, note: '' }]
  const smaller = LINES.flatMap((lines) => {
    const size = fit(...biggest, lines)
    return size ? [{ lines, note: sized(size) }] : []
  })
  return [{ lines: null, note: new Set(sizes.map(sized)).size > 1 ? 'Each as it is' : sized(biggest) }, ...smaller]
}

/** What is chosen at first: 4K becomes 1080p, and what is of a thrifty kind already only gets smaller with fewer pixels. */
export function firstChoice(files: VideoFile[]): Choice {
  const able = files.map(pictureOf).filter((one) => typeof one !== 'string')
  const smaller = resolutions(files).flatMap(({ lines }) => (lines ? [lines] : []))
  const isBig = able.some(({ size }) => Math.max(...size) > 3000 || Math.min(...size) > 1600)
  const isDone = able.length > 0 && able.every(({ picture }) => isThrifty(picture))
  return { lines: isBig || isDone ? (smaller[0] ?? null) : null, codec: 'hevc', quality: 'even', compress: true, chip: false }
}

/** What the choice comes to for the files. */
export function planOf(files: VideoFile[], choice: Choice): Plan {
  const plan: Plan = { jobs: [], left: [], before: 0, after: 0, room: 0 }
  for (const file of files) {
    const job = jobOf(file, choice)
    if ('why' in job) {
      plan.left.push(job)
      continue
    }
    plan.jobs.push(job)
    plan.before += file.entry.size
    plan.after += job.after
  }
  plan.room = plan.after + Math.max(0, ...plan.jobs.map(({ extra }) => extra))
  return plan
}

function jobOf(file: VideoFile, choice: Choice): Job | Left {
  const { entry, tracks, secs = 0 } = file
  const about = pictureOf(file)
  if (typeof about === 'string') return { file, why: about, hardly: false }
  const { picture, size } = about
  const { lines, codec, quality, chip } = choice
  const to = lines ? fit(...size, lines) : size
  if (!to) return { file, why: `it is ${sized(size)} already`, hardly: false }

  const others = tracks.reduce((sum, track) => sum + takes(track, secs), 0)
  // A file can't be all sound: then the guesses about it were wrong.
  const now = sizeOf(picture, secs) ?? Math.max(entry.size - others, entry.size * 0.2)
  const bits = Math.round(bitsOf(picture, (now * 8) / secs, size, to, choice))
  const made = (bits * secs) / 8
  const compressed = choice.compress ? heavy(file) : []
  const saved = compressed.reduce((sum, track) => sum + takes(track, secs) - (soundBits(track.channels) * secs) / 8, 0)
  const after = Math.max(made, entry.size - now - saved + made)
  if (after > entry.size * WORTH) return { file, why: 'it would hardly get smaller', hardly: true }
  // In Matroska the chip's picture is on the disk twice for a while.
  const extra = chip && !['mp4', 'm4v', 'mov'].includes(extension(entry.name)) ? made : 0
  const sound = compressed.map(({ index }) => index)
  return { file, options: { lines, codec, quality, chip: chip ? bits : null, sound }, from: sized(size), to: sized(to), after, extra }
}

/** What to say of the heavy sound in the files that can be made anew, if there is some. */
export function soundChoices(files: VideoFile[]): { compress: string; to: string; keep: string } | undefined {
  const able = files.filter((file) => typeof pictureOf(file) !== 'string')
  const tracks = able.flatMap((file) => heavy(file).map((track) => ({ track, secs: file.secs ?? 0 })))
  if (!tracks.length) return undefined
  const kinds = new Set(tracks.map(({ track }) => soundCodec(track)))
  const channels = tracks.map(({ track }) => track.channels ?? 2)
  const most = Math.max(...channels)
  const same = channels.every((count) => soundBits(count) === soundBits(most))
  const lost = [most > 6 && '7.1 becomes 5.1', tracks.some(({ track }) => track.profile?.includes('Atmos')) && 'without Atmos']
  const bytes = tracks.reduce((sum, { track, secs }) => sum + takes(track, secs), 0)
  const bits = `${same ? '' : 'up to '}${formatBitRate(soundBits(most))}`
  return {
    compress: `Compress ${kinds.size === 1 ? [...kinds][0] : 'heavy sound'}`,
    to: [`To ${formatCodec('eac3')}${same && most > 2 ? ' 5.1' : ''}, ${bits}`, ...lost.filter((part) => part !== false)].join('; '),
    keep: `${tracks.every(({ track }) => isLossless(track)) ? 'Lossless, ' : ''}about ${formatSize(Math.round(bytes))}`,
  }
}
