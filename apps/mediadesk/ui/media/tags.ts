import { invoke } from '@tauri-apps/api/core'
import { attempt, button, el, factList } from '../shared/dom'
import { EDIT_TAGS, isOn } from '../shared/modules'
import type { Entry } from '../shared/types'

/** One tag of a file, as a field to edit. */
export interface TagField {
  key: string
  label: string
  /** Empty when it isn't set. */
  value: string
  /** `long` has several lines, `short` takes little room beside the one before it. */
  type?: 'number' | 'long' | 'short'
  title?: string
}

/** The tags of a file: what they say, and how they are changed. */
export interface TagSheet {
  /** The module that changes them. */
  module: string
  fields: TagField[]
  /** The facts shown while they aren't edited; without a value they are not set. */
  rows: [string, string][]
  /** Writes the fields that changed, by their keys, and returns what the file says then. */
  save: (changed: Record<string, string>) => Promise<TagSheet>
}

export interface TagsOptions {
  onSaved: () => void
  /** Hears why the tags weren't saved, when the form is gone by then. */
  onFailed: (why: string) => void
}

/** A sound file's tags; one left out isn't set. */
export interface Tags {
  title?: string
  artist?: string
  album?: string
  track?: number
  lyrics?: string
}

/** The tags of a sound file. Lyrics have a place of their own below the facts. */
export function soundTags({ key }: Entry, tags: Tags): TagSheet {
  const fields: TagField[] = [
    { key: 'title', label: 'Title', value: tags.title ?? '' },
    { key: 'artist', label: 'Artist', value: tags.artist ?? '' },
    { key: 'album', label: 'Album', value: tags.album ?? '' },
    { key: 'track', label: 'Track', value: String(tags.track || ''), type: 'number' },
  ]
  return {
    module: EDIT_TAGS,
    rows: fields.map(({ label, value }) => [label, value]),
    fields: [...fields, { key: 'lyrics', label: 'Lyrics', value: tags.lyrics ?? '', type: 'long' }],
    save: async (changed) => {
      // An empty one is taken out of the file; a track has the number 0 then.
      const edit = Object.fromEntries(Object.entries(changed).map(([name, value]) => [name, name === 'track' ? Number(value) : value]))
      await invoke('set_tags', { key, edit })
      const now = Object.fromEntries(Object.entries(edit).map(([name, value]) => [name, value || undefined]))
      return soundTags({ key } as Entry, { ...tags, ...now })
    },
  }
}

/** The fields of a file's tags, with what saves them. */
export class TagForm {
  readonly element: HTMLFormElement
  private readonly fields: { key: string; field: HTMLInputElement | HTMLTextAreaElement; before: string }[]
  private readonly reminder = el('p', 'note warn', 'Save or cancel these changes first.')

  /** `onClosed` gets the tags as they are now when they were saved, `onFailed` why they weren't when the form is gone by then. */
  constructor(sheet: TagSheet, onClosed: (saved?: TagSheet) => void, onFailed: (why: string) => void) {
    this.fields = sheet.fields.map(({ key, value, type }) => {
      const field = type === 'long' ? el('textarea') : el('input')
      if (field instanceof HTMLTextAreaElement) field.rows = 4
      else field.type = type === 'number' ? 'number' : 'text'
      if (type === 'number') field.setAttribute('min', '0')
      field.value = value
      return { key, field, before: field.value }
    })
    this.reminder.hidden = true
    const error = el('p', 'error')
    error.hidden = true
    const save = el('button', 'primary', 'Save to the file')
    const cancel = button('', ['Cancel'], () => onClosed())
    const labels = sheet.fields.map(({ label, type, title }, i) => {
      const element = el('label', type ?? '', el('span', 'note muted', label), this.fields[i].field)
      if (title) element.title = title
      return element
    })
    const form = el('form', 'tag-form', ...labels, error, this.reminder, el('div', 'tag-buttons', save, cancel))
    form.autocomplete = 'off'
    form.addEventListener('submit', (event) => {
      event.preventDefault()
      if (!this.isChanged) return onClosed()
      const changed = Object.fromEntries(this.changed().map(({ key, field }) => [key, field.value.trim()]))
      save.disabled = cancel.disabled = true
      void attempt(error, async () => onClosed(await sheet.save(changed))).finally(() => {
        save.disabled = cancel.disabled = false
        if (!error.hidden && !form.isConnected) onFailed(error.textContent ?? '')
      })
    })
    // Escape leaves the form, but not with what was typed; the list mustn't hear it.
    form.addEventListener('keydown', (event) => {
      if (event.key !== 'Escape') return
      event.stopPropagation()
      if (!this.isChanged) onClosed()
    })
    this.element = form
  }

  private changed(): { key: string; field: HTMLInputElement | HTMLTextAreaElement }[] {
    return this.fields.filter(({ field, before }) => field.value.trim() !== before.trim())
  }

  /** Something was typed that isn't in the file. */
  get isChanged(): boolean {
    return this.changed().length > 0
  }

  /** Puts the cursor into the first field, or the first of these without a value. */
  focus(empty: string[] = []): void {
    const field = this.fields.find(({ key, before }) => empty.includes(key) && !before) ?? this.fields[0]
    field.field.focus()
  }

  /** Says, or no longer says, that something else waits for the editing to end. */
  remind(waits: boolean): void {
    this.reminder.hidden = !waits
    if (waits) this.reminder.scrollIntoView({ block: 'nearest' })
  }
}

/** The tags in the details: as facts, or as fields while they are edited. */
export class TagsView {
  readonly element = el('section', 'tags')
  /** Runs when the editing ends. */
  onClosed = (): unknown => undefined
  private form: TagForm | null = null
  private readonly entry: Entry
  private sheet: TagSheet
  private readonly options: TagsOptions

  constructor(entry: Entry, sheet: TagSheet, options: TagsOptions) {
    this.entry = entry
    this.sheet = sheet
    this.options = options
    this.read()
  }

  get editing(): boolean {
    return !!this.form
  }

  /** Something was typed that isn't in the file. */
  get unsaved(): boolean {
    return !!this.form?.isChanged
  }

  remind(waits: boolean): void {
    this.form?.remind(waits)
  }

  /** Shows the facts again after the fields. */
  private close(saved?: TagSheet): void {
    if (saved) this.sheet = saved
    this.form = null
    this.read()
    this.element.querySelector('button')?.focus()
    this.onClosed()
    if (saved) this.options.onSaved()
  }

  private read(): void {
    const { module, rows } = this.sheet
    const isSet = rows.some(([, value]) => value)
    const edit = isOn(module) ? [button('quiet', ['Edit'], () => this.edit())] : []
    const facts = factList(rows.map(([label, value]) => [label, value || 'Not set']))
    this.element.replaceChildren(el('h3', '', 'Tags', ...edit), isSet ? facts : el('p', 'muted', 'None in the file.'))
  }

  /** Puts fields in place of the facts. */
  edit(): void {
    if (this.form) return
    this.form = new TagForm(
      this.sheet,
      (saved) => this.close(saved),
      (why) => this.options.onFailed(`${this.entry.name}: ${why}`),
    )
    this.element.replaceChildren(el('h3', '', 'Tags'), this.form.element)
    this.form.focus()
  }
}
