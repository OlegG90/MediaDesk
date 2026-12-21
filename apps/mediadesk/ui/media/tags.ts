import { invoke } from '@tauri-apps/api/core'
import { attempt, button, el, factList } from '../shared/dom'
import { EDIT_TAGS, isOn } from '../shared/modules'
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

export interface TagsOptions {
  onSaved: () => void
  /** Hears why the tags weren't saved, when the form is gone by then. */
  onFailed: (why: string) => void
}

/** The tags in the details: as facts, or as fields while they are edited. */
export class TagsView {
  readonly element = el('section', 'tags')
  /** Runs when the editing ends. */
  onClosed = (): unknown => undefined
  private form: HTMLFormElement | null = null
  private isChanged = (): boolean => false
  private readonly reminder = el('p', 'note warn', 'Save or cancel these changes first.')
  private readonly entry: Entry
  private readonly tags: Tags
  private readonly options: TagsOptions

  constructor(entry: Entry, tags: Tags, options: TagsOptions) {
    this.entry = entry
    this.tags = tags
    this.options = options
    this.read()
  }

  get editing(): boolean {
    return !!this.form
  }

  /** Something was typed that isn't in the file. */
  get unsaved(): boolean {
    return this.editing && this.isChanged()
  }

  /** Says, or no longer says, that something else waits for the editing to end. */
  remind(waits: boolean): void {
    this.reminder.hidden = !waits
    if (waits) this.reminder.scrollIntoView({ block: 'nearest' })
  }

  /** Shows the facts again after the fields. */
  private close(): void {
    this.form = null
    this.read()
    this.element.querySelector('button')?.focus()
    this.onClosed()
  }

  private read(): void {
    const isSet = SHOWN.some((key) => this.tags[key] != null)
    const rows = SHOWN.map((key): [string, string] => [LABELS[key], String(this.tags[key] ?? 'Not set')])
    const edit = isOn(EDIT_TAGS) ? [button('quiet', ['Edit'], () => this.edit())] : []
    const head = el('h3', '', 'Tags', ...edit)
    this.element.replaceChildren(head, isSet ? factList(rows) : el('p', 'muted', 'None in the file.'))
  }

  /** Puts fields in place of the facts. */
  edit(): void {
    if (this.form) return
    const fields = (Object.keys(LABELS) as Key[]).map((key) => {
      const field = key === 'lyrics' ? el('textarea') : el('input')
      if (field instanceof HTMLTextAreaElement) field.rows = 4
      else field.type = key === 'track' ? 'number' : 'text'
      if (key === 'track') field.setAttribute('min', '0')
      const before = String(this.tags[key] || '')
      field.value = before
      return { key, field, before: field.value }
    })
    const changed = () => fields.filter(({ field, before }) => field.value.trim() !== before.trim())
    this.isChanged = () => changed().length > 0
    this.reminder.hidden = true
    const error = el('p', 'error')
    error.hidden = true
    const save = el('button', 'primary', 'Save to the file')
    const cancel = button('', ['Cancel'], () => this.close())
    const form = el(
      'form',
      'tag-form',
      ...fields.map(({ key, field }) => el('label', '', el('span', 'note muted', LABELS[key]), field)),
      error,
      this.reminder,
      el('div', 'tag-buttons', save, cancel),
    )
    form.autocomplete = 'off'
    form.addEventListener('submit', (event) => {
      event.preventDefault()
      if (!this.isChanged()) return this.close()
      // An empty one is taken out of the file; a track has the number 0 then.
      const edit = Object.fromEntries(
        changed().map(({ key, field }) => [key, key === 'track' ? Number(field.value) : field.value.trim()]),
      )
      save.disabled = cancel.disabled = true
      void attempt(error, async () => {
        await invoke('set_tags', { key: this.entry.key, edit })
        for (const [key, value] of Object.entries(edit)) Object.assign(this.tags, { [key]: value || undefined })
        this.close()
        this.options.onSaved()
      }).finally(() => {
        save.disabled = cancel.disabled = false
        if (!error.hidden && !form.isConnected) this.options.onFailed(`${this.entry.name}: ${error.textContent}`)
      })
    })
    // Escape leaves the form, but not with what was typed; the list mustn't hear it.
    form.addEventListener('keydown', (event) => {
      if (event.key !== 'Escape') return
      event.stopPropagation()
      if (!this.isChanged()) this.close()
    })
    this.form = form
    this.element.replaceChildren(el('h3', '', 'Tags'), form)
    fields[0].field.focus()
  }
}
