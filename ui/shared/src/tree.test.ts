import { describe, expect, it } from 'vitest'
import { buildTree, sortEntries } from './tree'
import type { Entry, Source } from './types'

const entry = (sourceId: string, folder: string, name: string, mtime = 0): Entry => ({
  key: `${sourceId}:${folder}/${name}`,
  folder,
  name,
  size: 1,
  mtime,
  mediaType: 'video',
  sourceId,
})

const source = (id: string): Source => ({ id, mediaType: 'video', path: `C:/${id}`, status: { state: 'available' } })

describe('sortEntries', () => {
  const entries = [entry('s1', '', 'b', 1), entry('s1', '', 'a', 2)]
  const names = (sorted: Entry[]) => sorted.map((e) => e.name)

  it('sorts by name and by date, both ways', () => {
    expect(names(sortEntries(entries, 'name', true))).toEqual(['a', 'b'])
    expect(names(sortEntries(entries, 'name', false))).toEqual(['b', 'a'])
    expect(names(sortEntries(entries, 'date', true))).toEqual(['b', 'a'])
  })

  it('leaves its input alone', () => {
    sortEntries(entries, 'name', true)
    expect(names(entries)).toEqual(['b', 'a'])
  })
})

describe('buildTree', () => {
  it('nests folders under their source', () => {
    const [first, second] = buildTree(
      [entry('s1', 'Show/S1', 'e1'), entry('s1', 'Show', 'extra'), entry('s2', '', 'film')],
      [source('s1'), source('s2')],
    )
    expect(first.name).toBe('C:/s1')
    expect(first.children[0].name).toBe('Show')
    expect(first.children[0].files[0].name).toBe('extra')
    expect(first.children[0].children[0].files[0].name).toBe('e1')
    expect(second.files[0].name).toBe('film')
  })

  it('drops entries of an unknown source', () => {
    expect(buildTree([entry('gone', '', 'x')], [source('s1')])[0].files).toEqual([])
  })
})
