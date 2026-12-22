import { expect, it } from 'vitest'
import type { Entry } from '../shared/types'
import { firstChoice, planOf, resolutions, soundChoices, type Choice } from './converting'
import type { StreamInfo } from './stream'
import type { VideoFile } from './tracks'

const MB = 1024 ** 2
const HOUR = 3600

const picture = (more: Partial<StreamInfo> = {}): StreamInfo => ({
  index: 0, codecType: 'video', codecName: 'h264', width: 1920, height: 1080, frameRate: '24/1', bitRate: 6_000_000, interlaced: false, marks: [], ...more,
})
const sound = (more: Partial<StreamInfo> = {}): StreamInfo => ({
  index: 1, codecType: 'audio', codecName: 'ac3', channels: 6, bitRate: 640_000, interlaced: false, marks: [], ...more,
})
const heavy = sound({ index: 2, codecName: 'dts', profile: 'DTS-HD MA', bitRate: 4_000_000 })

/** An hour that takes what its tracks do. */
function file(name: string, seen = picture(), tracks = [sound()]): VideoFile {
  const bits = [seen, ...tracks].reduce((sum, { bitRate = 0 }) => sum + bitRate, 0)
  const entry: Entry = { key: name, name, size: (bits / 8) * HOUR, mtime: 1, folder: '', sourceId: 's', kind: 'video', tags: false }
  return { entry, tracks, pictures: [seen], secs: HOUR }
}

const chosen = (more: Partial<Choice> = {}): Choice => ({ lines: null, codec: 'hevc', quality: 'even', compress: true, chip: false, ...more })
const videoBits = (one: VideoFile, choice: Choice): number => {
  const others = one.tracks.reduce((sum, { bitRate = 0 }) => sum + bitRate, 0)
  return (planOf([one], choice).jobs[0].after * 8) / HOUR - others
}

it('offers the sizes under that of the picture', () => {
  expect(resolutions([file('a.mkv')])).toEqual([
    { lines: null, note: '1920×1080' }, { lines: 720, note: '1280×720' }, { lines: 480, note: '854×480' },
  ])
  expect(resolutions([file('film.mkv', picture({ height: 800 }))])[1]).toEqual({ lines: 720, note: '1280×534' })
  // Shot upright, and a season with files of other sizes.
  expect(resolutions([file('a.mp4', picture({ width: 1080, height: 1920 }))])[1].note).toBe('720×1280')
  expect(resolutions([file('a.mkv', picture({ width: 1280, height: 720 })), file('b.mkv')])[0].note).toBe('Each as it is')
  expect(resolutions([file('a.avi', picture({ width: 640, height: 480 }))])).toHaveLength(1)
})

it('starts with fewer pixels only where the same number wouldn’t help or is too much', () => {
  expect(firstChoice([file('a.mkv')]).lines).toBeNull()
  expect(firstChoice([file('a.mkv', picture({ width: 3840, height: 1600 }))]).lines).toBe(1080)
  expect(firstChoice([file('a.mkv', picture({ codecName: 'hevc' }))]).lines).toBe(720)
  expect(firstChoice([file('a.mkv', picture({ codecName: 'hevc' })), file('b.mkv')]).lines).toBeNull()
})

it('estimates about what was measured', () => {
  expect(videoBits(file('a.mkv'), chosen())).toBeCloseTo(2_000_000, -5)
  const small = videoBits(file('a.mkv'), chosen({ lines: 720 }))
  expect(small).toBeGreaterThan(900_000)
  expect(small).toBeLessThan(1_400_000)
  expect(videoBits(file('a.mkv'), chosen({ quality: 'fine', codec: 'h264' }))).toBeCloseTo(4_200_000, -5)
  // What was encoded with care already.
  expect(planOf([file('a.mkv', picture({ codecName: 'hevc', bitRate: 1_000_000 }))], chosen())).toMatchObject({ jobs: [], left: [{ hardly: true }] })
})

it('leaves alone what can’t be converted or wouldn’t change', () => {
  const plan = planOf(
    [
      file('a.mkv'),
      file('hdr.mkv', picture({ transfer: 'smpte2084' })),
      file('dolby.mkv', picture({ dolbyVision: 5 })),
      file('small.mkv', picture({ width: 1280, height: 720 })),
      { ...file('two.mkv'), pictures: [picture(), picture()] },
    ],
    chosen({ lines: 720 }),
  )
  expect(plan.jobs.map(({ file, from, to }) => [file.entry.name, from, to])).toEqual([['a.mkv', '1920×1080', '1280×720']])
  expect(plan.left.map(({ why }) => why)).toEqual([
    'HDR can’t be converted yet', 'HDR can’t be converted yet', 'it is 1280×720 already', 'it has more than one picture',
  ])
})

it('compresses the heavy sound, and only that', () => {
  const film = file('a.mkv', picture(), [sound(), heavy])
  const [small] = planOf([film], chosen()).jobs
  const [kept] = planOf([film], chosen({ compress: false })).jobs
  expect([small.options.sound, kept.options.sound]).toEqual([[2], []])
  expect(kept.after - small.after).toBeCloseTo(((4_000_000 - 640_000) * HOUR) / 8)
  expect(soundChoices([film])).toEqual({ compress: 'Compress DTS-HD MA', to: 'To E-AC-3 5.1, 640 kb/s', keep: `Lossless, about ${(4e6 * HOUR / 8 / MB / 1024).toFixed(1)} GB` })
  expect(soundChoices([file('a.mkv')])).toBeUndefined()

  const atmos = sound({ codecName: 'truehd', profile: 'Dolby TrueHD + Dolby Atmos', channels: 8, bitRate: 4_000_000 })
  expect(soundChoices([file('b.mkv', picture(), [atmos])])?.to).toBe('To E-AC-3 5.1, 640 kb/s; 7.1 becomes 5.1; without Atmos')
  const stereo = sound({ codecName: 'flac', channels: 2, bitRate: 900_000 })
  expect(soundChoices([film, file('c.mkv', picture(), [stereo])])).toMatchObject({ compress: 'Compress heavy sound', to: 'To E-AC-3, up to 640 kb/s' })
  // It takes no more than it would compressed.
  expect(soundChoices([file('d.mkv', picture(), [sound({ codecName: 'flac', channels: 1, bitRate: 100_000 })])])).toBeUndefined()
})

it('tells the chip how many bits to use, and counts its picture twice where it is copied', () => {
  const [mkv, mp4] = ['a.mkv', 'a.mp4'].map((name) => planOf([file(name)], chosen({ chip: true })))
  const { chip } = mkv.jobs[0].options
  expect(chip).toBe(3_600_000)
  expect(mkv.room - mkv.after).toBeCloseTo((3_600_000 * HOUR) / 8)
  expect(mp4.room).toBe(mp4.after)
  expect(planOf([file('a.mkv')], chosen()).jobs[0].options.chip).toBeNull()
})
