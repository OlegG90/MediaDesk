import { expect, it } from 'vitest'
import { languages, pictureRows, trackLine, type StreamInfo } from './stream'

const stream = (more: Partial<StreamInfo>): StreamInfo => ({ index: 0, codecType: 'video', interlaced: false, marks: [], ...more })
const picture = (more: Partial<StreamInfo>) => Object.fromEntries(pictureRows(stream(more)))

it('describes an HDR film', () => {
  const film = stream({
    codecName: 'hevc',
    profile: 'Main 10',
    level: 153,
    width: 3840,
    height: 1714,
    aspect: '1920:857',
    frameRate: '24000/1001',
    pixelFormat: 'yuv420p10le',
    transfer: 'smpte2084',
    primaries: 'bt2020',
    bitRate: 6_000_000,
  })
  expect(pictureRows(film, 800, 1_000_000_000)).toEqual([
    ['Codec', 'HEVC, Main 10, level 5.1'],
    ['Resolution', '3840×1714, 4K'],
    ['Frame rate', '23.976 fps'],
    ['Colour', '10-bit, 4:2:0'],
    ['HDR', 'HDR10, BT.2020'],
    ['Bitrate', '6.0 Mb/s'],
    ['Size', '572.2 MB, 60% of the file'],
  ])
})

it('leaves out what a file does not say', () => {
  expect(picture({ codecName: 'h264', level: 41, width: 1920, height: 1080, aspect: '16:9', pixelFormat: 'yuv420p' })).toEqual({
    Codec: 'H.264, level 4.1',
    Resolution: '1920×1080, 16:9',
    Colour: '8-bit, 4:2:0',
  })
  expect(picture({ frameRate: '0/0', level: -99 })).toEqual({ Codec: 'Unknown codec' })
})

it('calls an upright clip by its frame too', () => {
  expect(picture({ width: 1080, height: 1920 }).Resolution).toBe('1080×1920')
  expect(picture({ width: 2160, height: 3840 }).Resolution).toBe('2160×3840, 4K')
})

it('tells the kinds of HDR and old video apart', () => {
  expect(picture({ transfer: 'arib-std-b67' }).HDR).toBe('HLG')
  expect(picture({ transfer: 'smpte2084', dolbyVision: 8 }).HDR).toBe('Dolby Vision 8, HDR10')
  expect(picture({ transfer: 'smpte2084', dolbyVision: 5 }).HDR).toBe('Dolby Vision 5')
  expect(picture({ transfer: 'bt709' }).HDR).toBeUndefined()
  expect(picture({ frameRate: '25/1', interlaced: true })['Frame rate']).toBe('25 fps, interlaced')
})

it('describes a sound track', () => {
  const sound = (more: Partial<StreamInfo>) => trackLine(stream({ codecType: 'audio', ...more }), 100)
  const dub = { codecName: 'ac3', channels: 6, channelLayout: '5.1(side)', sampleRate: 48000, bitRate: 448000, language: 'ukr' }
  expect(sound({ ...dub, title: 'Dub', marks: ['Default'] })).toEqual({
    name: 'Ukrainian',
    kind: 'AC-3 5.1',
    marks: ['Default'],
    more: 'Dub · 48 kHz · 448 kb/s',
    size: '5.3 MB',
  })
  expect(sound({ codecName: 'dts', profile: 'DTS-HD MA', channels: 8, channelLayout: '7.1' }).kind).toBe('DTS-HD MA 7.1')
  expect(sound({ codecName: 'truehd', profile: 'Dolby TrueHD + Dolby Atmos', channels: 8 }).kind).toBe('TrueHD Atmos 8 ch')
  expect(sound({ codecName: 'aac', profile: 'LC', channels: 2, channelLayout: 'stereo' }).kind).toBe('AAC 2.0')
})

it('describes subtitles, and takes the size the file states', () => {
  const subtitles = (more: Partial<StreamInfo>) => trackLine(stream({ codecType: 'subtitle', ...more }), 100)
  expect(subtitles({ codecName: 'subrip', language: 'ger', title: 'forced', marks: ['Forced'], sizeBytes: 2048, bitRate: 50 })).toEqual({
    name: 'German',
    kind: 'SRT',
    marks: ['Forced'],
    more: 'Text',
    size: '2 KB',
  })
  expect(subtitles({ codecName: 'hdmv_pgs_subtitle', language: 'und' })).toMatchObject({ name: 'Language not set', more: 'Pictures' })
  expect(subtitles({ language: 'Klingon (tlh)' }).name).toBe('Klingon (tlh)')
})

it('lists the languages by name, with the one the track has', () => {
  const all = languages('und')
  expect(all[0]).toEqual(['und', 'Language not set'])
  // Each code is one the window has a name for.
  expect(all.filter(([code, name]) => code === name)).toEqual([])
  expect(languages('deu')).toHaveLength(all.length)
  expect(languages('deu')).toContainEqual(['deu', 'German'])
  expect(languages('Klingon')).toContainEqual(['Klingon', 'Klingon'])
})
