import { attempt, button, ChangeList, files, find, type Entry, type Outcome, type Preview } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'

const TEMPLATE = `
  <h2></h2>
  <form autocomplete="off">
    <p class="rename-given">
      <label>Title <input class="title" type="text" placeholder="From each name" /></label>
      <label>Year <input class="year" type="text" inputmode="numeric" maxlength="4" placeholder="From each name" /></label>
    </p>
    <p class="error" hidden></p>
    <p class="summary muted"></p>
    <p class="dialog-buttons">
      <button type="submit" class="apply primary"></button>
      <button type="button" class="close"></button>
    </p>
  </form>
`

/** The dialog that names films and episodes by the section's templates: a preview, then the ticked ones. */
export class RenameDialog {
  readonly element = document.createElement('section')
  private readonly heading: HTMLElement
  private readonly title: HTMLInputElement
  private readonly year: HTMLInputElement
  private readonly error: HTMLElement
  private readonly summary: HTMLElement
  private readonly list = new ChangeList(() => this.renderButton())
  private readonly applyButton: HTMLButtonElement
  private readonly closeButton: HTMLButtonElement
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
    for (const input of [this.title, this.year]) {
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
    for (const input of [this.title, this.year]) {
      input.value = ''
      input.disabled = false
    }
    this.closeButton.textContent = 'Cancel'
    this.element.hidden = false
    this.title.focus()
    void this.load()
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
    const args = { keys, title: this.title.value.trim() || null, year: this.year.value.trim() || null }
    await attempt(this.error, async () => {
      try {
        const preview = await invoke<Preview>('plugin:video|rename_preview', args)
        if (turn !== this.turn) return
        this.preview = preview
        this.summary.textContent = preview.unchanged ? `${files(preview.unchanged)} named so already.` : ''
        this.list.show(preview)
        this.renderButton()
      } catch (error) {
        // An old question's trouble is of no interest.
        if (turn === this.turn) throw error
      }
    })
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
      outcome = await invoke<Outcome>('plugin:video|rename_apply', { id, keys })
    })
    this.setApplying(false)
    this.onApplied()
    if (outcome && !outcome.notes.length) return this.hide()
    // What was asked is done; another rename starts from the menu.
    this.title.disabled = this.year.disabled = true
    this.applyButton.hidden = true
    this.closeButton.textContent = 'Close'
    if (!outcome) return
    this.summary.textContent = `${files(outcome.done)} renamed. Not done:`
    this.list.showNotes(outcome)
  }

  private setApplying(applying: boolean): void {
    this.applying = applying
    for (const control of [this.title, this.year, this.closeButton]) control.disabled = applying
    this.list.lock()
  }
}

interface NameTemplates {
  film: string
  episode: string
}

const SETTINGS = `
  <h2>File names</h2>
  <p class="muted">{n} title, {y} year, {s00e00} episode number, {t} episode name. An empty field goes back to the usual template.</p>
  <p class="error" hidden></p>
  <form class="inline-form" autocomplete="off">
    <input class="film" type="text" aria-label="Film template" title="Films" />
    <input class="episode" type="text" aria-label="Episode template" title="Episodes" />
  </form>
`

/** The templates in the section's settings. */
export class NameSettings {
  readonly element = document.createElement('div')
  private readonly film: HTMLInputElement
  private readonly episode: HTMLInputElement
  private readonly error: HTMLElement

  constructor() {
    this.element.innerHTML = SETTINGS
    this.film = find<HTMLInputElement>(this.element, '.film')
    this.episode = find<HTMLInputElement>(this.element, '.episode')
    this.error = find(this.element, '.error')
    const form = find(this.element, 'form')
    form.append(button('', ['Save'], () => void this.save()))
    form.addEventListener('submit', (event) => event.preventDefault())
  }

  /** Reads the templates in use. */
  load(): Promise<void> {
    return attempt(this.error, async () => this.fill(await invoke<NameTemplates>('plugin:video|name_templates')))
  }

  private save(): Promise<void> {
    const templates = { film: this.film.value, episode: this.episode.value }
    return attempt(this.error, async () => this.fill(await invoke<NameTemplates>('plugin:video|set_name_templates', templates)))
  }

  private fill({ film, episode }: NameTemplates): void {
    this.film.value = film
    this.episode.value = episode
  }
}
