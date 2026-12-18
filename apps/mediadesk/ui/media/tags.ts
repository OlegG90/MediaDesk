import { invoke } from '@tauri-apps/api/core'
import { attempt, button, el, factList } from '../shared/dom'
import type { Entry } from '../shared/types'

/** A sound file's tags; one left out isn't set. */
export interface Tags {
  title?: string
  artist?: string
  album?: string
  track?: number
  lyrics?: string
}

type Key = keyof Tags

const LABELS: Record<Key, string> = { title: 'Title', artist: 'Artist', album: 'Album', track: 'Track', lyrics: 'Lyrics' }
/** Lyrics have a place of their own below. */
const SHOWN: Key[] = ['title', 'artist', 'album', 'track']

/** The tags in the details: as facts, or as fields while they are edited. */
export class TagsView {
  readonly element = el('section', 'tags')
  private readonly entry: Entry
  private readonly tags: Tags
  private readonly onSaved: () => void

  constructor(entry: Entry, tags: Tags, onSaved: () => void) {
    this.entry = entry
    this.tags = tags
    this.onSaved = onSaved
    this.read()
  }

  private read(): void {
    const isSet = SHOWN.some((key) => this.tags[key] != null)
    const rows = SHOWN.map((key): [string, string] => [LABELS[key], String(this.tags[key] ?? 'Not set')])
    const head = el('h3', '', 'Tags', button('quiet', ['Edit'], () => this.edit()))
    this.element.replaceChildren(head, isSet ? factList(rows) : el('p', 'muted', 'None in the file.'))
  }

  /** Puts fields in place of the facts. */
  edit(): void {
    const fields = (Object.keys(LABELS) as Key[]).map((key) => {
      const field = key === 'lyrics' ? el('textarea') : el('input')
      if (field instanceof HTMLTextAreaElement) field.rows = 4
      else field.type = key === 'track' ? 'number' : 'text'
      if (key === 'track') field.setAttribute('min', '1')
      const before = String(this.tags[key] ?? '')
      field.value = before
      return { key, field, before: field.value }
    })
    const error = el('p', 'error')
    error.hidden = true
    const save = el('button', 'primary', 'Save to the file')
    const cancel = button('', ['Cancel'], () => this.read())
    const form = el(
      'form',
      'tag-form',
      ...fields.map(({ key, field }) => el('label', '', el('span', 'note muted', LABELS[key]), field)),
      error,
      el('div', 'tag-buttons', save, cancel),
    )
    form.autocomplete = 'off'
    form.addEventListener('submit', (event) => {
      event.preventDefault()
      const changed = fields.filter(({ field, before }) => field.value.trim() !== before.trim())
      if (!changed.length) return this.read()
      // An empty one is taken out of the file; a track has the number 0 then.
      const edit = Object.fromEntries(
        changed.map(({ key, field }) => [key, key === 'track' ? Number(field.value) : field.value.trim()]),
      )
      save.disabled = cancel.disabled = true
      void attempt(error, async () => {
        await invoke('set_tags', { key: this.entry.key, edit })
        this.onSaved()
      }).finally(() => (save.disabled = cancel.disabled = false))
    })
    this.element.replaceChildren(el('h3', '', 'Tags'), form)
    fields[0].field.focus()
  }
}
