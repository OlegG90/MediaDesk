import { expect, it } from 'vitest'
import type { Entry } from '../shared/types'
import { joinAuthors, languageName, splitAuthors } from './books'
import { compare, isFine, isRepairable, summary, verdict, type Finding, type Result } from './findings'

it('keeps the names of authors apart', () => {
  for (const names of [[], ['Olena Made-Up'], ['Olena Made-Up', 'Marko Sample'], ['Made-Up, Olena'], ['Made-Up, Olena', 'Marko Sample']]) {
    expect(splitAuthors(joinAuthors(names))).toEqual(names)
  }
  expect(joinAuthors(['A B', 'C D'])).toBe('A B, C D')
  expect(splitAuthors(' A B ,, C D; ')).toEqual(['A B ,, C D'])
})

it('says a language by its name', () => {
  expect(['en', 'uk', '', 'not a code!'].map(languageName)).toEqual(['English', 'Ukrainian', '', 'not a code!'])
})

const ERROR: Finding = { text: 'x', place: 'y', weight: 'error', remedy: 'none' }
const WARNING: Finding = { ...ERROR, weight: 'warning', remedy: 'tags' }

const book = (name: string, findings: Finding[], isProtected = false): Result => ({
  entry: { name } as Entry,
  checked: { findings, protected: isProtected, size: 1, mtime: 1 },
})
const FAILED: Result = { entry: { name: 'gone' } as Entry, failed: 'why' }

it('says what was found', () => {
  expect(verdict(book('a', [ERROR, ERROR, WARNING]))).toEqual({ text: '2 errors, 1 warning', tone: 'error' })
  expect(verdict(book('a', [WARNING]))).toEqual({ text: '1 warning', tone: 'warn' })
  expect([verdict(book('a', [], true)).text, verdict(FAILED).text]).toEqual(['protected', 'couldn’t be read'])
  expect([book('a', []), book('a', [], true), book('a', [ERROR]), FAILED].map(isFine)).toEqual([true, false, false, false])
  expect(isRepairable(book('a', [ERROR, { ...ERROR, remedy: 'repair' }]))).toBe(true)
  expect(isRepairable(book('a', [ERROR]))).toBe(false)
})

it('sums the books up', () => {
  const fine = book('a', [])
  expect(summary([fine])).toBe('Nothing is wrong with it.')
  expect(summary([fine, fine])).toBe('Nothing was found: all 2 are fine.')
  expect(summary([fine, fine, book('a', [ERROR, WARNING]), book('b', [WARNING])])).toBe('Nothing was changed. 2 are fine, 1 has errors, 1 has only warnings.')
  expect(summary([book('a', [], true), FAILED])).toBe('Nothing was changed. 1 is protected with DRM and can’t be checked, 1 couldn’t be read.')
  expect(summary([fine, FAILED], true)).toBe('Tags were saved. 1 is fine, 1 couldn’t be read.')
})

it('puts the worst first', () => {
  const all = [book('b', [], true), book('w', [WARNING]), FAILED, book('e10', [ERROR]), book('e2', [ERROR]), book('z', [ERROR, ERROR])]
  expect(all.sort(compare).map(({ entry }) => entry.name)).toEqual(['z', 'e2', 'e10', 'w', 'gone', 'b'])
})
