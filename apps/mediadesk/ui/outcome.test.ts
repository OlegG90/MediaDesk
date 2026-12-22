import { expect, it } from 'vitest'
import { outcome, timeLeft } from './outcome'

const over = { state: 'over', made: [] as string[], edited: [] as string[], saved: 0, notes: [] as string[], stopped: false, replaceable: 0 } as const

it('says what came of the tools', () => {
  expect(outcome({ ...over, made: ['A (2).mkv'], saved: 88 * 1024 ** 2 })).toBe('A (2).mkv is ready, 88 MB smaller')
  expect(outcome({ ...over, made: ['a', 'b'], saved: 2048 })).toBe('2 new files are ready, 2 KB smaller together')
  expect(outcome({ ...over, made: ['a', 'b'] })).toBe('2 new files are ready')
  expect(outcome({ ...over, made: ['a'], stopped: true })).toBe('Stopped. 1 new file made before that stays')
  expect(outcome({ ...over, stopped: true })).toBe('Stopped. Nothing was changed')
  expect(outcome(over)).toBe('Nothing was changed')
  expect(outcome({ ...over, edited: ['A.mkv'] })).toBe('A.mkv is changed')
  expect(outcome({ ...over, edited: ['a', 'b'], made: ['c'], saved: 9 })).toBe('2 files are changed, 1 new file is ready')
  expect(outcome({ ...over, edited: ['a', 'b'], stopped: true })).toBe('Stopped. 2 files are changed')
})

it('says how long the rest takes', () => {
  expect([10, 60, 300, 3570, 3600, 6030, 7100].map(timeLeft)).toEqual([
    'less than a minute left', 'about 1 min left', 'about 5 min left', 'about 1 h left', 'about 1 h left',
    'about 1 h 40 min left', 'about 2 h left',
  ])
})
