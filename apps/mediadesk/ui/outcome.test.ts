import { expect, it } from 'vitest'
import { fileNote, fileSize, outcome, timeLeft, type FileRun } from './outcome'

const over = { state: 'over', made: [] as string[], edited: [] as string[], repaired: false, saved: 0, notes: [] as string[], stopped: false, replaceable: 0, files: [] as FileRun[] } as const

it('says what came of the tools', () => {
  expect(outcome({ ...over, made: ['A (2).mkv'], saved: 88 * 1024 ** 2 })).toBe('A (2).mkv is ready, 88 MB smaller')
  expect(outcome({ ...over, made: ['a', 'b'], saved: 2048 })).toBe('2 new files are ready, 2 KB smaller together')
  expect(outcome({ ...over, made: ['a', 'b'] })).toBe('2 new files are ready')
  expect(outcome({ ...over, made: ['a'], stopped: true })).toBe('Stopped. 1 new file made before that stays')
  expect(outcome({ ...over, made: ['a.epub', 'b.epub'], repaired: true, saved: 9 })).toBe('2 books are repaired')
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

it('says what becomes of a file', () => {
  const file = { name: 'A.mkv', size: 5 * 1024 ** 3 }
  expect(fileNote({ ...file, state: 'waiting' })).toBe('waiting')
  expect(fileNote({ ...file, state: 'running', percent: 0, left: null })).toBe('0%')
  expect(fileNote({ ...file, state: 'running', percent: 37, left: 2100 })).toBe('37% · about 35 min left')
  expect(fileNote({ ...file, state: 'made', new_size: 1, took: 2880 })).toBe('took 48 min')
  expect(fileNote({ ...file, state: 'made', new_size: 1, took: 3900 })).toBe('took 1 h 5 min')
  expect(fileNote({ ...file, state: 'made', new_size: 1, took: 7200 })).toBe('took 2 h')
  expect(fileNote({ ...file, state: 'failed', why: 'no space' })).toBe('no space')
})

it('says how much smaller a file is', () => {
  const size = 5 * 1024 ** 3
  expect(fileSize({ name: 'A.mkv', size, state: 'waiting' })).toBe('5 GB')
  expect(fileSize({ name: 'A.mkv', size, state: 'made', new_size: 2 * 1024 ** 3 })).toBe('5 GB → 2 GB, −60%')
  expect(fileSize({ name: 'A.mkv', size, state: 'made', new_size: size })).toBe('5 GB → 5 GB')
})
