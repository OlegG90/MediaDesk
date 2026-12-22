import { expect, it } from 'vitest'
import type { Entry } from '../shared/types'
import type { StreamInfo } from './stream'
import { abilities, chosen, groupFiles, planOf, setDefault, settled, type VideoFile } from './tracks'

const track = (index: number, codecType: string, language: string, sizeBytes?: number): StreamInfo => ({
  index, codecType, codecName: 'ac3', language, sizeBytes, interlaced: false, marks: [],
})
const file = (name: string, tracks: StreamInfo[]): VideoFile => ({
  entry: { key: name, name, size: 1000, mtime: 1, folder: '', sourceId: 's', kind: 'video', tags: false } satisfies Entry,
  tracks,
  pictures: [],
})

it('puts files with the same tracks together, wherever the tracks are in the file', () => {
  const groups = groupFiles([
    file('e1', [track(1, 'audio', 'eng', 100)]),
    file('e2', [track(1, 'audio', 'eng', 100), track(2, 'audio', 'ger', 200)]),
    file('e3', [track(2, 'audio', 'eng', 300), track(3, 'audio', 'ger', 400)]),
  ])
  expect(groups.map(({ files }) => files.map(({ entry }) => entry.name))).toEqual([['e2', 'e3'], ['e1']])
  expect(groups[0].tracks.map(({ sizeBytes }) => sizeBytes)).toEqual([200, 300])

  expect(planOf(groups)).toMatchObject({ files: [], edited: 0 })
  groups[0].choices[1].kept = false
  const plan = planOf(groups)
  expect(plan.files.map(({ entry, without }) => [entry.name, without])).toEqual([['e2', [2]], ['e3', [3]]])
  expect(plan).toMatchObject({ before: 2000, after: 1400, unsure: false, silent: false })
})

it('says when no sound is left, and when a size is not known', () => {
  const groups = groupFiles([file('film', [track(1, 'audio', 'eng'), track(2, 'subtitle', 'eng', 5)])])
  groups[0].choices[1].kept = false
  expect(planOf(groups)).toMatchObject({ silent: false, unsure: false, after: 995 })
  groups[0].choices[0].kept = false
  expect(planOf(groups)).toMatchObject({ silent: true, unsure: true })

  // A silent film loses no sound.
  const silent = groupFiles([file('old', [track(1, 'subtitle', 'eng', 5)])])
  silent[0].choices[0].kept = false
  expect(planOf(silent).silent).toBe(false)
})

it('tells what is different about the tracks that stay', () => {
  const tracks = [{ ...track(1, 'audio', 'eng', 100), title: 'One', marks: ['Default', 'Commentary'] }, track(2, 'audio', 'und', 100), track(3, 'subtitle', 'eng', 5)]
  const groups = groupFiles([file('a.mkv', tracks), file('b.mkv', tracks)])
  const [{ choices }] = groups
  choices[1].name = ' Дубляж '
  setDefault(groups[0], 1, true)
  const changes = [{ index: 1, default: false }, { index: 2, name: 'Дубляж', default: true }]
  const plan = planOf(groups, ['a.mkv'])
  expect(plan).toMatchObject({ edited: 1, before: 1000, after: 1000 })
  expect(plan.files.map(({ changes, inFile }) => [changes, inFile])).toEqual([[changes, true], [changes, false]])
  expect(chosen(tracks[0], choices[0]).marks).toEqual(['Commentary'])

  // Once a track goes, so does what was changed about it, and a new file is needed.
  choices[1].kept = false
  expect(planOf(groups, ['a.mkv']).files[0]).toMatchObject({ without: [2], changes: [changes[0]], inFile: false })
  choices[1].kept = true
  choices[1].name = ''
  setDefault(groups[0], 1, false)
  setDefault(groups[0], 0, true)
  expect(planOf(groups).files).toEqual([])
})

it('keeps apart files that can be given different things', () => {
  const tracks = [track(1, 'audio', 'eng')]
  expect(groupFiles([file('a.mkv', tracks), file('b.webm', tracks), file('c.mp4', tracks), file('d.mov', tracks)])).toHaveLength(3)
  expect(abilities('e.AVI', tracks[0])).toMatchObject({ name: true, language: false, default: false, forced: false })
  expect(abilities('e.avi', track(2, 'subtitle', 'eng')).name).toBe(false)
})

it('leaves an MP4 a default track of each kind', () => {
  const tracks = [{ ...track(1, 'audio', 'eng'), marks: ['Default'] }, track(2, 'audio', 'ukr'), track(3, 'audio', 'ger')]
  const [mp4] = groupFiles([file('a.mp4', tracks)])
  setDefault(mp4, 2, true)
  mp4.choices[2].kept = false
  expect(settled(mp4).map((choice) => choice.default)).toEqual([true, false, true])
  expect(planOf([mp4]).files[0]).toMatchObject({ without: [3], changes: [] })
  mp4.choices[0].kept = false
  expect(planOf([mp4]).files[0]).toMatchObject({ without: [1, 3], changes: [{ index: 2, default: true }] })

  const [mkv] = groupFiles([file('a.mkv', tracks)])
  mkv.choices[0].kept = false
  expect(planOf([mkv]).files[0].changes).toEqual([])
})
