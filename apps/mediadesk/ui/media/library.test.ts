import { describe, expect, it } from 'vitest'
import { buildItems, distinct, emptyIn, folderContents, searchItems, sortItems, sourceNames, splitName, valuesOf } from './library'
import type { Entry, Source } from '../shared/types'

const entry = (sourceId: string, folder: string, name: string, more: Partial<Entry> = {}): Entry => ({
  key: `${sourceId}:${folder}/${name}`,
  folder,
  name,
  size: 1,
  mtime: 0,
  sourceId,
  kind: 'video',
  tags: false,
  ...more,
})

const source = (id: string, path: string): Source => ({
  id,
  path,
  network: path.startsWith('\\\\'),
  empty: [],
  status: { state: 'available' },
})

const local = source('s1', 'C:\\Videos')
const share = source('s2', '\\\\nas\\Download')

describe('distinct', () => {
  it('has a file of two sources once', () => {
    const [outer, inner] = [source('s1', 'C:\\Media'), source('s2', 'c:\\media\\Films\\')]
    const items = buildItems([entry('s1', 'Films', 'A.mkv'), entry('s1', '', 'A.mkv'), entry('s2', '', 'A.mkv')], [outer, inner])
    expect(distinct(items).map(({ entry }) => entry.key).sort()).toEqual(['s1:/A.mkv', 's2:/A.mkv'])
  })
})

describe('splitName', () => {
  it('finds the extension', () => {
    expect(splitName('A.Film.2020.mkv')).toEqual({ title: 'A.Film.2020', ext: 'MKV' })
    expect(splitName('A.Book.fb2.zip')).toEqual({ title: 'A.Book', ext: 'FB2.ZIP' })
    expect(splitName('noext')).toEqual({ title: 'noext', ext: '' })
  })
})

describe('sourceNames', () => {
  it('is the folder name, or the path when two are alike', () => {
    expect([...sourceNames([local, share]).values()]).toEqual(['Videos', 'Download'])
    expect([...sourceNames([local, source('s3', 'D:\\videos')]).values()]).toEqual(['C:\\Videos', 'D:\\videos'])
    expect([...sourceNames([source('s4', 'D:\\')]).values()]).toEqual(['D:'])
    expect([...sourceNames([local, { ...share, name: 'Nas' }]).values()]).toEqual(['Videos', 'Nas'])
  })
})

describe('buildItems', () => {
  it('finds copies in other sources by name and size', () => {
    const [a, b, , other] = buildItems(
      [
        entry('s1', '', 'film.mkv', { size: 5 }),
        entry('s2', 'New', 'Film.mkv', { size: 5 }),
        entry('s2', '', 'film.mkv', { size: 4 }),
        entry('s1', 'x', 'film.mkv', { size: 5 }),
      ],
      [local, share],
    )
    expect(a.copies).toEqual([b])
    expect(b.copies).toEqual([a, other])
    expect(b.place).toBe('Download › New')
  })

  it('does not call covers copies', () => {
    const cover = { kind: 'other' } as const
    const items = buildItems([entry('s1', '', 'a.jpg', cover), entry('s2', '', 'a.jpg', cover)], [local, share])
    expect(items.map((item) => item.copies)).toEqual([[], []])
  })

  it('takes one file seen through two sources for one', () => {
    const inner = source('s3', 'C:\\Videos\\Films\\')
    const items = buildItems([entry('s1', 'Films', 'a.mkv'), entry('s3', '', 'a.mkv')], [local, inner])
    expect(items.map((item) => item.copies)).toEqual([[], []])
  })

  it('leaves out a codec that repeats the extension, and unknown sources', () => {
    const items = buildItems(
      [entry('s1', '', 'a.mp3', { codec: 'MP3' }), entry('s1', '', 'b.mkv', { codec: 'hevc' }), entry('gone', '', 'c.mkv')],
      [local],
    )
    expect(items.map((item) => item.codec)).toEqual(['', 'HEVC'])
    expect(valuesOf(items, 'ext')).toEqual(['MKV', 'MP3'])
  })
})

describe('searchItems', () => {
  it('looks for every word in the name, the place and the tags', () => {
    const items = buildItems([entry('s2', 'Show', 'Pilot.mkv')], [share])
    expect(searchItems(items, ' Pilot download')).toEqual(items)
    expect(searchItems(items, 'pilot videos')).toEqual([])
    expect(searchItems(items, ' ')).toEqual(items)
    const songs = buildItems([entry('s2', '', '01.flac', { words: 'First Snow Koval' })], [share])
    expect(searchItems(songs, 'koval 01')).toEqual(songs)
  })
})

describe('sortItems', () => {
  const items = buildItems(
    [entry('s1', '', 'e10.mkv', { mtime: 1 }), entry('s1', '', 'e2.mkv', { mtime: 1 }), entry('s1', '', 'e1.mkv', { mtime: 2 })],
    [local],
  )
  const titles = (...by: [Parameters<typeof sortItems>[1], boolean]): string[] =>
    sortItems(items, ...by).map((item) => item.title)

  it('counts numbers in names, and breaks ties by name', () => {
    expect(titles('name', true)).toEqual(['e1', 'e2', 'e10'])
    expect(titles('date', true)).toEqual(['e2', 'e10', 'e1'])
    expect(titles('date', false)).toEqual(['e1', 'e2', 'e10'])
    expect(items[0].title).toBe('e10')
  })
})

describe('folderContents', () => {
  it('lists the subfolders with their files and the files of one folder', () => {
    const items = buildItems(
      [entry('s1', 'Show/S2', 'a'), entry('s1', 'Show/S1', 'b'), entry('s1', 'Show/S1', 'c'), entry('s1', 'Show', 'd')],
      [local],
    )
    const { folders, files } = folderContents(items, ['Show'])
    expect(folders.map(([name, inside]) => [name, inside.length])).toEqual([['S1', 2], ['S2', 1]])
    expect(files.map((item) => item.title)).toEqual(['d'])
  })

  it('lists the folders without files once, and only those in this one', () => {
    const items = buildItems([entry('s1', 'Show/S1', 'b')], [local])
    const source = { ...local, empty: ['Show/S1/Extras', 'Show/S2', 'Show/S3/a', 'Show/S3/b', 'Shows'] }
    const { folders } = folderContents(items, ['Show'], emptyIn(source, ['Show']))
    expect(folders.map(([name, inside]) => [name, inside.length])).toEqual([['S1', 1], ['S2', 0], ['S3', 0]])
    expect(folderContents([], ['Show', 'S2'], emptyIn(source, ['Show', 'S2'])).folders).toEqual([])
  })
})
