import { expect, test } from 'vitest'
import type { Entry } from '../shared/types'
import { counted, leftOut, titleOf } from './subject'

const entry = (name: string, kind: Entry['kind']): Entry => ({ name, kind }) as Entry
const [film, clip] = [entry('Film.mkv', 'video'), entry('Clip.mp4', 'video')]
const [book, words] = [entry('Book.epub', 'book'), entry('Film.srt', 'subtitles')]

test('counts files by their kind', () => {
  expect(counted([film])).toBe('1 video')
  expect(counted([film, clip])).toBe('2 videos')
  expect(counted([book])).toBe('1 book')
  expect(counted([film, book])).toBe('2 files')
  expect(counted([words, words])).toBe('2 files')
})

test('says what a dialog is about', () => {
  expect(titleOf({ what: 'the selection', entries: [film, clip], many: true, others: [] })).toBe('2 videos in the selection')
  expect(titleOf({ what: 'Film.mkv', entries: [film], many: false, others: [] })).toBe('Film.mkv')
})

test('names the files left out and why', () => {
  expect(leftOut([])).toEqual([])
  expect(leftOut([words])).toEqual([['Film.srt', 'Left out: it isn’t a video']])
  expect(leftOut([words, book, film])).toEqual([
    ['Film.mkv', 'Left out: its format isn’t supported'],
    ['2 other files', 'Left out: they aren’t videos'],
  ])
})
