import { expect, it } from 'vitest'
import { outcome } from './outcome'

const over = { state: 'over', made: [] as string[], saved: 0, notes: [] as string[], stopped: false, replaceable: 0 } as const

it('says what came of the tools', () => {
  expect(outcome({ ...over, made: ['A (2).mkv'], saved: 88 * 1024 ** 2 })).toBe('A (2).mkv is ready, 88 MB smaller')
  expect(outcome({ ...over, made: ['a', 'b'], saved: 2048 })).toBe('2 new files are ready, 2 KB smaller together')
  expect(outcome({ ...over, made: ['a', 'b'] })).toBe('2 new files are ready')
  expect(outcome({ ...over, made: ['a'], stopped: true })).toBe('Stopped. 1 new file made before that stays')
  expect(outcome({ ...over, stopped: true })).toBe('Stopped. No new file was made')
  expect(outcome(over)).toBe('No new file was made')
})
