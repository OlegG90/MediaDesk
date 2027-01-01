import { describe, expect, it } from 'vitest'
import { fate, label, outcome } from './library-fix'
import type { Fixed } from './library-report'

describe('label', () => {
  it('counts what is ticked', () => {
    expect(label('repair', 0)).toBe('Repair…')
    expect(label('tags', 1200)).toBe('Write Calibre’s into the files (1,200)…')
  })
})

describe('fate', () => {
  it('says when nothing can be had back', () => {
    expect(fate('delete', true)).toContain('go to the Recycle Bin')
    expect(fate('delete', false)).toContain('they are gone for good')
    expect(fate('tags', false)).toContain('the files as they are now will be gone for good')
  })
})

describe('outcome', () => {
  const fixed: Fixed = { kind: 'named', fix: 'tags', done: 2, left: [], stopped: false }

  it('says what was done and what wasn’t', () => {
    expect(outcome(fixed, true)).toBe('2 files have Calibre’s title and authors now; the old ones are in the Recycle Bin.')
    expect(outcome({ ...fixed, fix: 'repair', done: 1 }, true)).toBe('1 file was repaired; the old one is in the Recycle Bin.')
    expect(outcome({ ...fixed, kind: 'empty', fix: 'delete', done: 1 }, false)).toBe('1 folder was deleted.')
    const left = [{ name: 'a', path: 'a', why: 'no' }]
    expect(outcome({ ...fixed, done: 0, left, stopped: true }, true)).toBe('Nothing was changed. It was stopped before the rest. 1 was left alone:')
  })
})
