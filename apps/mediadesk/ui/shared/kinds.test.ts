import { expect, test } from 'vitest'
import { isFor, kindsOf } from './kinds'
import type { Action } from './types'

const action = (kinds?: Action['kinds']): Action => ({ id: 'action-1', name: 'Fix', command: 'fix', args: '%f', kinds })

test('an action is for the kinds it names', () => {
  expect(isFor(action(['subtitles', 'video']), 'video')).toBe(true)
  expect(isFor(action(['subtitles', 'video']), 'book')).toBe(false)
  expect(kindsOf(action(['subtitles', 'video']))).toEqual(['Video', 'Subtitles'])
  expect(kindsOf(action(['other']))).toEqual(['Other files'])
})

test('an action without kinds is for any file', () => {
  for (const kinds of [undefined, []]) {
    expect(isFor(action(kinds), 'other')).toBe(true)
    expect(kindsOf(action(kinds))).toEqual(['Any file'])
  }
})
