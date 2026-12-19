import { invoke } from '@tauri-apps/api/core'
import { GROUPS, type NameTemplates } from './media/templates'
import { attempt, el } from './shared/dom'

type Samples = Record<keyof NameTemplates, { name: string } | { problem: string }>

/** The templates files are renamed by, in the settings. */
export class NameSettings {
  readonly element = el('div')
  private readonly inputs = new Map<keyof NameTemplates, HTMLInputElement>()
  private readonly samples = new Map<keyof NameTemplates, HTMLElement>()
  /** Counts the questions: a late answer to an earlier one is dropped. */
  private turn = 0
  private readonly error = el('p', 'error')

  constructor() {
    this.error.hidden = true
    const rows = GROUPS.map(({ key, label, fields }) => {
      const input = el('input', 'mono')
      input.spellcheck = false
      input.addEventListener('input', () => void this.showSamples().catch(console.error))
      const sample = el('span', 'note')
      this.inputs.set(key, input)
      this.samples.set(key, sample)
      return el('label', 'card template', el('span', '', label), input, el('span', 'note muted', fields), sample)
    })
    const form = el('form', 'cards', ...rows, el('div', '', el('button', '', 'Save')))
    form.autocomplete = 'off'
    form.addEventListener('submit', (event) => {
      event.preventDefault()
      const templates = this.typed
      void attempt(this.error, async () => this.fill(await invoke<NameTemplates>('set_name_templates', { templates })))
    })
    const note = 'Rename uses the template for the kind of file. An empty field goes back to the usual one.'
    this.element.append(el('p', 'muted', note), this.error, form)
  }

  /** Reads the templates in use. */
  load(): Promise<void> {
    return attempt(this.error, async () => this.fill(await invoke<NameTemplates>('name_templates')))
  }

  private fill(templates: NameTemplates): void {
    for (const [key, input] of this.inputs) input.value = templates[key]
    void this.showSamples().catch(console.error)
  }

  private get typed(): NameTemplates {
    return Object.fromEntries([...this.inputs].map(([key, input]) => [key, input.value])) as unknown as NameTemplates
  }

  /** Shows a made-up file's name by each template, or why it can't be used. */
  private async showSamples(): Promise<void> {
    const turn = ++this.turn
    const samples = await invoke<Samples>('sample_names', { templates: this.typed })
    if (turn !== this.turn) return
    for (const [key, element] of this.samples) {
      const sample = samples[key]
      element.textContent = 'name' in sample ? sample.name : `This can’t be used: ${sample.problem}`
      element.classList.toggle('error', 'problem' in sample)
    }
  }
}
