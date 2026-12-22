import { formatBitRate, formatCodec, formatSampleRate, formatSize } from '../shared/format'
import type { Track } from './details'

/** A track of a video, as ffprobe describes it. */
export interface StreamInfo {
  /** Its number in the file. */
  index: number
  codecType: string
  codecName?: string
  profile?: string
  level?: number
  width?: number
  height?: number
  aspect?: string
  frameRate?: string
  interlaced: boolean
  pixelFormat?: string
  transfer?: string
  primaries?: string
  dolbyVision?: number
  channels?: number
  channelLayout?: string
  sampleRate?: number
  bitRate?: number
  sizeBytes?: number
  language?: string
  title?: string
  marks: string[]
}

type Row = [string, string]

/** What a track takes of the file: as stored, or by its bitrate. */
export function sizeOf({ sizeBytes, bitRate }: StreamInfo, secs?: number): number | undefined {
  return sizeBytes ?? (bitRate && secs ? (bitRate * secs) / 8 : undefined)
}

/** Subtitles kept as text take next to nothing, so it doesn't matter that their size is mostly not stated. */
export const isText = ({ codecType, codecName }: StreamInfo): boolean => codecType === 'subtitle' && !PICTURES.has(codecName ?? '')

/** The picture's rows for the details. */
export function pictureRows(stream: StreamInfo, secs?: number, fileSize?: number): Row[] {
  const rows: [string, string | undefined][] = [
    ['Codec', joined([codec(stream), stream.profile, level(stream)])],
    ['Resolution', joined([pixels(stream), aspect(stream.aspect)])],
    ['Frame rate', joined([frameRate(stream.frameRate), stream.interlaced && 'interlaced'])],
    ['Colour', colour(stream.pixelFormat)],
    ['HDR', hdr(stream)],
    ['Bitrate', stream.bitRate ? formatBitRate(stream.bitRate) : undefined],
    ['Size', share(sizeOf(stream, secs), fileSize)],
  ]
  return rows.filter((row): row is Row => !!row[1])
}

/** A sound track or subtitles as a line of the details. */
export function trackLine(stream: StreamInfo, secs?: number): Track {
  const { codecType, codecName = '', sampleRate, bitRate, title = '', marks } = stream
  const sound = codecType === 'audio'
  const size = sizeOf(stream, secs)
  const more = [
    // Often the mark again.
    !marks.some((mark) => mark.toLowerCase() === title.toLowerCase()) && title,
    sound ? sampleRate && formatSampleRate(sampleRate) : codecName && (PICTURES.has(codecName) ? 'Pictures' : 'Text'),
    sound && bitRate && formatBitRate(bitRate),
  ]
  return {
    name: language(stream.language),
    kind: [sound ? soundCodec(stream) : codec(stream), sound && channels(stream)].filter(Boolean).join(' '),
    marks,
    more: more.filter(Boolean).join(' · '),
    size: size === undefined ? undefined : formatSize(Math.round(size)),
  }
}

/** Subtitles kept as pictures: they can't be edited or searched as text. */
const PICTURES = new Set(['hdmv_pgs_subtitle', 'dvd_subtitle', 'dvb_subtitle', 'xsub'])

const joined = (parts: (string | false | undefined)[]): string => parts.filter(Boolean).join(', ')

const codec = ({ codecName }: StreamInfo): string => (codecName ? formatCodec(codecName) : 'Unknown codec')

/** DTS and Dolby say in the profile which of their kinds it is. */
export function soundCodec(stream: StreamInfo): string {
  const { codecName, profile = '' } = stream
  if (codecName === 'dts' && profile.startsWith('DTS')) return profile
  return profile.includes('Atmos') ? `${codec(stream)} Atmos` : codec(stream)
}

/** `5.1` for ffprobe's `5.1(side)`. */
function channels({ channels, channelLayout }: StreamInfo): string {
  const layout = channelLayout?.replace(/\(.*\)$/, '') ?? ''
  if (/^\d+\.\d+/.test(layout)) return layout
  if (channels === 1 || channels === 2) return `${channels}.0`
  return channels ? `${channels} ch` : ''
}

/** The level as people write it; each codec counts it its own way. */
function level({ codecName, level }: StreamInfo): string | undefined {
  if (!level || level < 0) return undefined
  if (codecName === 'h264') return `level ${(level / 10).toFixed(1)}`
  if (codecName === 'hevc') return `level ${(level / 30).toFixed(1)}`
  if (codecName === 'av1') return `level ${2 + (level >> 2)}.${level & 3}`
  return undefined
}

function pixels({ width, height }: StreamInfo): string | undefined {
  if (!width || !height) return undefined
  // Films cut off at the sides or at the top are still called by the full frame.
  const [long, short] = [Math.max(width, height), Math.min(width, height)]
  const named = long > 5000 || short > 2880 ? ', 8K' : long > 3000 || short > 1600 ? ', 4K' : ''
  return `${width}×${height}${named}`
}

/** Only a ratio people know: a cropped film has one like `1920:803`. */
const aspect = (ratio?: string): string | undefined => (/^\d{1,2}:\d{1,2}$/.test(ratio ?? '') ? ratio : undefined)

/** `23.976 fps` for ffprobe's `24000/1001`. */
function frameRate(rate?: string): string | undefined {
  const [frames, secs = 1] = (rate ?? '').split('/').map(Number)
  return frames && secs ? `${Number((frames / secs).toFixed(3))} fps` : undefined
}

/** The bits and the sampling in ffprobe's pixel format, e.g. `yuv420p10le`. */
function colour(format = ''): string | undefined {
  const [, sampling, bits = '8'] = /^yuvj?(4\d\d)p(\d+)?/.exec(format) ?? []
  return sampling && `${bits}-bit, ${[...sampling].join(':')}`
}

function hdr({ transfer, primaries, dolbyVision }: StreamInfo): string | undefined {
  const curve = transfer === 'smpte2084' ? 'HDR10' : transfer === 'arib-std-b67' ? 'HLG' : undefined
  const dolby = dolbyVision === undefined ? undefined : `Dolby Vision ${dolbyVision}`
  if (!curve && !dolby) return undefined
  // Profile 5 uses the same curve, but has no picture other players can show.
  return joined([dolby, dolbyVision === 5 ? undefined : curve, primaries === 'bt2020' && 'BT.2020'])
}

function share(size?: number, fileSize?: number): string | undefined {
  if (size === undefined) return undefined
  const text = formatSize(Math.round(size))
  return fileSize ? `${text}, ${Math.min(100, Math.round((size / fileSize) * 100))}% of the file` : text
}

/** The languages a track can be given, by the codes that Matroska and MP4 both take. */
const CODES = (
  'afr alb ara arm aze baq bel ben bos bul cat chi cze dan dut eng est fin fre geo ger gle glg gre heb hin hrv hun ice ind ' +
  'ita jpn kan kaz kor lat lav lit mac mal may mon nep nor per pol por pan rum rus slo slv spa srp swa swe tam tel tha tur ' +
  'ukr urd uzb vie wel'
).split(' ')

/** The languages to choose from as codes and names, with the one the track has. */
export function languages(now: string): [code: string, name: string][] {
  const names = new Map(CODES.map((code) => [language(code), code]))
  // `deu` is the same as `ger`, and a file may have either.
  if (now !== 'und') names.set(language(now), now)
  const sorted = [...names].sort(([a], [b]) => a.localeCompare(b))
  return [['und', language()], ...sorted.map(([name, code]): [string, string] => [code, name])]
}

const LANGUAGES = new Intl.DisplayNames(['en'], { type: 'language', fallback: 'none' })

/** A language by its code in the file, e.g. `Ukrainian` for `ukr`. */
export function language(code?: string): string {
  if (!code || code === 'und') return 'Language not set'
  try {
    return LANGUAGES.of(code) ?? code
  } catch {
    // Not a code at all: some files have the name itself there.
    return code
  }
}
