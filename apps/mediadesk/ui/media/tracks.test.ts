import { expect, it } from 'vitest'
import type { Entry } from '../shared/types'
import type { StreamInfo } from './stream'
import { groupFiles, planOf, type VideoFile } from './tracks'

const track = (index: number, codecType: string, language: string, sizeBytes?: number): StreamInfo => ({
  index, codecType, codecName: 'ac3', language, sizeBytes, interlaced: false, marks: [],
})
const file = (name: string, tracks: StreamInfo[]): VideoFile => ({
  entry: { key: name, name, size: 1000, mtime: 1, folder: '', sourceId: 's', kind: 'video', tags: false } satisfies Entry,
  tracks,
})

it('puts files with the same tracks together, wherever the tracks are in the file', () => {
  const groups = groupFiles([
    file('e1', [track(1, 'audio', 'eng', 100)]),
    file('e2', [track(1, 'audio', 'eng', 100), track(2, 'audio', 'ger', 200)]),
    file('e3', [track(2, 'audio', 'eng', 300), track(3, 'audio', 'ger', 400)]),
  ])
  expect(groups.map(({ files }) => files.map(({ entry }) => entry.name))).toEqual([['e2', 'e3'], ['e1']])
  expect(groups[0].tracks.map(({ sizeBytes }) => sizeBytes)).toEqual([200, 300])

  expect(planOf(groups)).toMatchObject({ files: [], tracks: 0 })
  groups[0].kept[1] = false
  const plan = planOf(groups)
  expect(plan.files.map(({ entry, without }) => [entry.name, without])).toEqual([['e2', [2]], ['e3', [3]]])
  expect(plan).toMatchObject({ tracks: 1, before: 2000, after: 1400, unsure: false, silent: false })
})

it('says when no sound is left, and when a size is not known', () => {
  const groups = groupFiles([file('film', [track(1, 'audio', 'eng'), track(2, 'subtitle', 'eng', 5)])])
  groups[0].kept[1] = false
  expect(planOf(groups)).toMatchObject({ silent: false, unsure: false, after: 995 })
  groups[0].kept[0] = false
  expect(planOf(groups)).toMatchObject({ silent: true, unsure: true, tracks: 2 })

  // A silent film loses no sound.
  const silent = groupFiles([file('old', [track(1, 'subtitle', 'eng', 5)])])
  silent[0].kept[0] = false
  expect(planOf(silent).silent).toBe(false)
})
