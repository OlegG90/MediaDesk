import { invoke } from '@tauri-apps/api/core'
import { EDIT_BOOK_TAGS } from '../shared/modules'
import type { Entry } from '../shared/types'
import type { TagSheet } from './tags'

/** What the tags of a book say; empty where there is nothing. */
export interface BookTags {
  title: string
  authors: string[]
  series: string
  number: string
  language: string
  description: string
}

/** What the app reads from a book. */
export interface BookInfo extends BookTags {
  /** `EPUB 3`, `FB2`. */
  format: string
  /** DRM keeps it from being changed. */
  protected: boolean
}

/** The names as they are edited: a comma inside one of them, as in `Made-Up, Olena`, makes semicolons part them. */
export function joinAuthors(authors: string[]): string {
  const hasComma = authors.some((name) => name.includes(','))
  // One name alone needs something to tell it from two.
  return hasComma ? authors.map((name) => `${name};`).join(' ') : authors.join(', ')
}

export const splitAuthors = (text: string): string[] =>
  text.split(text.includes(';') ? ';' : ',').map((name) => name.trim()).filter(Boolean)

const languages = new Intl.DisplayNames(['en'], { type: 'language', fallback: 'none' })

/** `English` for `en`; what isn't a language stays as the file has it. */
export function languageName(code: string): string {
  try {
    return languages.of(code) ?? code
  } catch {
    return code
  }
}

/** The tags of a book. */
export function bookTags(entry: Entry, tags: BookTags): TagSheet {
  const { title, authors, series, number, language, description } = tags
  return {
    module: EDIT_BOOK_TAGS,
    rows: [
      ['Title', title],
      ['Authors', authors.join(', ')],
      ['Series', [series, number].filter(Boolean).join(', ')],
      ['Language', language && languageName(language)],
    ],
    fields: [
      { key: 'title', label: 'Title', value: title },
      { key: 'authors', label: 'Authors', value: joinAuthors(authors), title: 'Several are parted with commas, or with semicolons when a name has a comma' },
      { key: 'series', label: 'Series', value: series },
      { key: 'number', label: 'Number', value: number, type: 'short' },
      { key: 'language', label: 'Language', value: language, title: 'A code such as en or uk' },
      { key: 'description', label: 'Description', value: description, type: 'long' },
    ],
    save: async (changed) => {
      const { authors: names, ...rest } = changed
      const edit: Partial<BookTags> = { ...rest, ...(names === undefined ? {} : { authors: splitAuthors(names) }) }
      await invoke('set_book_tags', { key: entry.key, edit })
      return bookTags(entry, { ...tags, ...edit })
    },
  }
}
