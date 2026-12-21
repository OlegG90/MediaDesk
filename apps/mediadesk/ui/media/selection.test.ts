import { expect, test } from 'vitest'
import type { Item } from './library'
import { Selection } from './selection'

/** Files by their keys; those in capitals are in a folder that is offline. */
const items = (keys: string): Item[] =>
  [...keys].map((key) => ({ entry: { key }, source: { status: { state: key < 'a' ? 'unavailable' : 'available' } } }) as Item)
const ticked = (selection: Selection): string => selection.items.map(({ entry }) => entry.key).join('')

test('ticks files one by one, in the order of the list', () => {
  const selection = new Selection()
  selection.show(items('abcXd'))
  for (const key of 'cadXa') selection.toggle(key)
  expect(ticked(selection)).toBe('cd')
})

test('ticks a range from the file last clicked, either way', () => {
  const selection = new Selection()
  selection.show(items('abcXdef'))
  selection.extend('b')
  expect(ticked(selection)).toBe('b')
  selection.extend('d')
  expect(ticked(selection)).toBe('bcd')
  selection.toggle('f')
  selection.extend('e')
  expect(ticked(selection)).toBe('bcdef')
  selection.clear()
  selection.toggle('c')
  selection.extend('a')
  expect(ticked(selection)).toBe('abc')
})

test('a file that is no longer shown is no longer ticked', () => {
  const selection = new Selection()
  selection.show(items('abX'))
  selection.all()
  expect([ticked(selection), selection.isAll]).toEqual(['ab', true])
  expect([selection.isWithin(items('abc')), selection.isWithin(items('a'))]).toEqual([true, false])
  selection.show(items('bc'))
  selection.show(items('abc'))
  expect([ticked(selection), selection.isAll]).toEqual(['b', false])
})
