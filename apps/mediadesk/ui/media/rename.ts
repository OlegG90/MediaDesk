import { invoke } from '@tauri-apps/api/core'
import { files } from '../shared/format'
import { ChangeList } from '../shared/changes'
import { attempt, el, find } from '../shared/dom'
import type { Entry, Outcome, Preview } from '../shared/types'
import { GROUPS, type NameTemplates, typedIn } from './templates'

/** A preview with the groups of files in it, and the templates they were named by. */
interface Shown extends Preview {
  groups: (keyof NameTemplates)[]
  templates: NameTemplates
}

const TEMPLATE = `
  <h2></h2>
  <form autocomplete="off">
    <p class="rename-given">
      <label>Title <input class="title" type="text" placeholder="From each name" /></label>
      <label>Year <input class="year" type="text" inputmode="numeric" maxlength="4" placeholder="From each name" /></label>
    </p>
    <div class="rename-templates"></div>
    <p class="error" hidden></p>
    <p class="summary muted"></p>
    <p class="dialog-buttons">
      <button type="submit" class="apply primary"></button>
      <button type="button" class="close"></button>
    </p>
  </form>
`

/** The dialog that names files by templates, those in the settings unless others are typed: a preview, then the ticked ones. */
export class RenameDialog {
  readonly element = document.createElement('section')
  private readonly heading: HTMLElement
  private readonly given: HTMLElement
  private readonly title: HTMLInputElement
  private readonly year: HTMLInputElement
  private readonly error: HTMLElement
  private readonly summary: HTMLElement
  private readonly list = new ChangeList(() => this.renderButton())
  private readonly applyButton: HTMLButtonElement
  private readonly closeButton: HTMLButtonElement
  /** The field of each group's template, in its row. */
  private readonly templates = new Map<keyof NameTemplates, HTMLInputElement>()
  /** The fields have the templates of the settings, or what was typed since. */
  private filled = false
  private keys: string[] = []
  /** The preview on screen; null while there is none to apply. */
  private preview: Preview | null = null
  /** The files are being renamed: the dialog stays until it can say how that went. */
  private applying = false
  /** Counts what the dialog was asked, so that a late answer to an earlier question is dropped. */
  private turn = 0
  private typing = 0
  private readonly onApplied: () => void

  constructor(onApplied: () => void) {
    this.onApplied = onApplied
    this.element.className = 'dialog rename-dialog'
    this.element.hidden = true
    this.element.setAttribute('role', 'dialog')
    this.element.setAttribute('aria-label', 'Rename')
    this.element.innerHTML = TEMPLATE
    this.heading = find(this.element, 'h2')
    this.given = find(this.element, '.rename-given')
    this.title = find<HTMLInputElement>(this.element, '.title')
    this.year = find<HTMLInputElement>(this.element, '.year')
    this.error = find(this.element, '.error')
    this.summary = find(this.element, '.summary')
    this.summary.after(this.list.element)
    this.applyButton = find<HTMLButtonElement>(this.element, '.apply')
    this.closeButton = find<HTMLButtonElement>(this.element, '.close')
    this.closeButton.addEventListener('click', () => this.hide())
    this.element.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') this.hide()
    })
    for (const { key, label, fields } of GROUPS) {
      const input = el('input', 'mono')
      input.spellcheck = false
      this.templates.set(key, input)
      find(this.element, '.rename-templates').append(
        el('label', 'template', el('span', '', label), input, el('span', 'note muted', fields)),
      )
    }
    for (const input of this.inputs) {
      input.addEventListener('input', () => {
        // What is on screen no longer fits what is typed.
        this.drop()
        this.typing = window.setTimeout(() => void this.load(), 300)
      })
    }
    find(this.element, 'form').addEventListener('submit', (event) => {
      event.preventDefault()
      void this.apply()
    })
  }

  /** Opens the dialog over `entries`; `what` says which they are. */
  show(what: string, entries: Entry[]): void {
    if (this.applying) return
    this.list.clear()
    this.applyButton.hidden = false
    this.summary.textContent = ''
    this.keys = entries.map(({ key }) => key)
    this.heading.textContent = `Rename ${what}`
    this.filled = false
    for (const input of this.inputs) {
      input.value = ''
      input.disabled = false
    }
    // Which groups there are comes with the preview.
    for (const input of this.templates.values()) input.parentElement!.hidden = true
    this.closeButton.textContent = 'Cancel'
    this.element.hidden = false
    // Sound files are named by their tags alone.
    const hasVideo = entries.some(({ kind }) => kind === 'video')
    this.given.hidden = !hasVideo
    ;(hasVideo ? this.title : this.closeButton).focus()
    void this.load()
  }

  /** What can be typed into. */
  private get inputs(): HTMLInputElement[] {
    return [this.title, this.year, ...this.templates.values()]
  }

  hide(): void {
    if (this.applying) return
    this.drop()
    this.element.hidden = true
  }

  /** Lets go of the preview and of any answer still to come. */
  private drop(): void {
    window.clearTimeout(this.typing)
    this.turn++
    this.preview = null
    this.renderButton()
  }

  private async load(): Promise<void> {
    this.drop()
    const { turn, keys } = this
    const templates = this.filled ? typedIn(this.templates) : null
    const args = { keys, title: this.title.value.trim() || null, year: this.year.value.trim() || null, templates }
    await attempt(this.error, async () => {
      try {
        const preview = await invoke<Shown>('rename_preview', args)
        if (turn !== this.turn) return
        this.preview = preview
        if (!this.filled) this.showTemplates(preview)
        this.summary.textContent = preview.unchanged ? `${files(preview.unchanged)} named so already.` : ''
        this.list.show(preview)
        this.renderButton()
      } catch (error) {
        // An old question's trouble is of no interest.
        if (turn !== this.turn) return
        this.summary.textContent = ''
        this.list.showNone()
        throw error
      }
    })
  }

  /** Fills in the fields of the groups that are there. */
  private showTemplates({ groups, templates }: Shown): void {
    this.filled = true
    for (const [key, input] of this.templates) {
      input.value = templates[key]
      // An empty field stands for the one in the settings.
      input.placeholder = templates[key]
      input.parentElement!.hidden = !groups.includes(key)
    }
  }

  private renderButton(): void {
    const length = this.preview ? this.list.ticked().length : 0
    this.applyButton.disabled = !length
    this.applyButton.textContent = this.preview ? `Rename ${files(length)}` : 'Rename'
  }

  private async apply(): Promise<void> {
    const keys = this.list.ticked()
    if (!this.preview || !keys.length) return
    const { id } = this.preview
    // A plan is applied once.
    this.drop()
    this.setApplying(true)
    let outcome: Outcome | undefined
    await attempt(this.error, async () => {
      outcome = await invoke<Outcome>('rename_apply', { id, keys })
    })
    this.setApplying(false)
    this.onApplied()
    if (outcome && !outcome.notes.length) return this.hide()
    // What was asked is done; another rename starts from the menu.
    for (const input of this.inputs) input.disabled = true
    this.applyButton.hidden = true
    this.closeButton.textContent = 'Close'
    if (!outcome) return
    this.summary.textContent = `${files(outcome.done)} renamed. Not done:`
    this.list.showNotes(outcome)
  }

  private setApplying(applying: boolean): void {
    this.applying = applying
    for (const control of [...this.inputs, this.closeButton]) control.disabled = applying
    this.list.lock()
  }
}
