import { invoke } from '@tauri-apps/api/core'
import { attempt, el } from './shared/dom'

interface NameTemplates {
  film: string
  episode: string
  audio: string
}

/** Each kind of file with what its template may have. */
const GROUPS: [keyof NameTemplates, string, string][] = [
  ['film', 'Films', '{n} title, {y} year'],
  ['episode', 'Episodes', '{n} title, {y} year, {s00e00} episode number, {t} episode name'],
  ['audio', 'Audio', '{artist}, {title}, {album} and {track} from the tags'],
]

/** The templates files are renamed by, in the settings. */
export class NameSettings {
  readonly element = el('div')
  private readonly inputs = new Map<keyof NameTemplates, HTMLInputElement>()
  private readonly error = el('p', 'error')

  constructor() {
    this.error.hidden = true
    const rows = GROUPS.map(([key, label, fields]) => {
      const input = el('input', 'mono')
      input.spellcheck = false
      this.inputs.set(key, input)
      return el('label', 'card template', el('span', '', label), input, el('span', 'note muted', fields))
    })
    const form = el('form', 'cards', ...rows, el('div', '', el('button', '', 'Save')))
    form.autocomplete = 'off'
    form.addEventListener('submit', (event) => {
      event.preventDefault()
      const templates = Object.fromEntries([...this.inputs].map(([key, input]) => [key, input.value]))
      void attempt(this.error, async () => this.fill(await invoke<NameTemplates>('set_name_templates', { templates })))
    })
    const note = 'Rename uses the template for the kind of file. An empty field goes back to the usual one.'
    this.element.append(el('h2', '', 'File names'), el('p', 'muted', note), this.error, form)
  }

  /** Reads the templates in use. */
  load(): Promise<void> {
    return attempt(this.error, async () => this.fill(await invoke<NameTemplates>('name_templates')))
  }

  private fill(templates: NameTemplates): void {
    for (const [key, input] of this.inputs) input.value = templates[key]
  }
}
