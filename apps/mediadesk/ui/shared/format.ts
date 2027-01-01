/** A human-readable file size, e.g. `1.5 MB`. */
export function formatSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '—'
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  let value = bytes
  let i = 0
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024
    i += 1
  }
  const rounded = Number.isInteger(value) ? String(value) : value.toFixed(1)
  return `${rounded} ${units[i]}`
}

/** A duration in seconds as `m:ss` or `h:mm:ss`. */
export function formatDuration(secs: number): string {
  if (!Number.isFinite(secs) || secs < 0) return '—'
  const total = Math.round(secs)
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  const pad = (n: number) => String(n).padStart(2, '0')
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`
}

/** A bitrate, e.g. `448 kb/s` or `6.0 Mb/s`. */
export function formatBitRate(bits: number): string {
  return bits < 1_000_000 ? `${Math.round(bits / 1000)} kb/s` : `${(bits / 1_000_000).toFixed(1)} Mb/s`
}

/** A sample rate, e.g. `44.1 kHz`. */
export const formatSampleRate = (hertz: number): string => `${hertz / 1000} kHz`

/** A file time in seconds as a local date, e.g. `2026-12-17`. */
export function formatDate(secs: number): string {
  // Sweden writes dates the ISO way.
  return new Date(secs * 1000).toLocaleDateString('sv-SE')
}

const CODECS: Record<string, string> = {
  h264: 'H.264',
  mpeg1video: 'MPEG-1',
  mpeg2video: 'MPEG-2',
  mpeg4: 'MPEG-4',
  msmpeg4v2: 'MS MPEG-4',
  msmpeg4v3: 'MS MPEG-4',
  wmv1: 'WMV',
  wmv2: 'WMV',
  wmv3: 'WMV',
  vc1: 'VC-1',
  theora: 'Theora',
  ac3: 'AC-3',
  eac3: 'E-AC-3',
  truehd: 'TrueHD',
  opus: 'Opus',
  vorbis: 'Vorbis',
  subrip: 'SRT',
  hdmv_pgs_subtitle: 'PGS',
  dvd_subtitle: 'VobSub',
  mov_text: 'MOV text',
}

/** A codec as people write it, e.g. `H.264` for ffprobe's `h264`. */
export function formatCodec(name: string): string {
  if (name !== name.toLowerCase()) return name
  if (name.startsWith('pcm_')) return 'PCM'
  return CODECS[name] ?? name.toUpperCase()
}

/** `1 book`, `1,500 books`. */
export const count = (n: number, one: string, many = `${one}s`): string => `${n.toLocaleString('en')} ${n === 1 ? one : many}`

/** `1 file`, `2 files`. */
export const files = (n: number): string => count(n, 'file')
