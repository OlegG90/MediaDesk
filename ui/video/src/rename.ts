import { attempt, button, el, find, type Change, type Entry, type Outcome, type Preview } from '@mediahub/ui-shared'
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
    <ul class="changes"></ul>
    <p class="dialog-buttons">
      <button type="submit" class="apply primary"></button>
      <button type="button" class="close"></button>
    </p>
  </form>
`

const files = (count: number): string => `${count} ${count === 1 ? 'file' : 'files'}`

/** The dialog that names films and episodes by the section's templates: a preview, then the ticked ones. */
export class RenameDialog {
  readonly element = document.createElement('section')
  private readonly heading: HTMLElement
  private readonly title: HTMLInputElement
  private readonly year: HTMLInputElement
  private readonly error: HTMLElement
  private readonly summary: HTMLElement
  private readonly list: HTMLElement
  private readonly applyButton: HTMLButtonElement
  private readonly closeButton: HTMLButtonElement
  private keys: string[] = []
  /** The preview on screen; null while there is none to apply. */
  private preview: Preview | null = null
  /** Kept while the title and year are typed. */
  private unticked = new Set<string>()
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
    this.list = find(this.element, '.changes')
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
    this.unticked.clear()
    this.applyButton.hidden = false
    this.summary.textContent = ''
    this.keys = entries.map(({ key }) => key)
    this.heading.textContent = `Rename ${what}`
    for (const input of [this.title, this.year]) {
      input.value = ''
      input.disabled = false
    }
    this.list.replaceChildren()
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
        this.renderPreview(preview)
      } catch (error) {
        // An old question's trouble is of no interest.
        if (turn === this.turn) throw error
      }
    })
  }

  private renderPreview({ changes, skipped, unchanged }: Preview): void {
    this.summary.textContent = unchanged ? `${files(unchanged)} named so already.` : ''
    this.list.replaceChildren(
      ...changes.map((change) => this.changeRow(change)),
      ...skipped.map(({ name, why }) => el('li', '', el('div', '', name, el('div', 'note warn', why)))),
    )
    this.renderButton()
  }

  private changeRow({ key, folder, oldName, newName, beside, conflict }: Change): HTMLElement {
    const tick = el('input')
    tick.type = 'checkbox'
    tick.checked = !conflict && !this.unticked.has(key)
    tick.disabled = conflict !== undefined
    tick.addEventListener('change', () => {
      if (tick.checked) this.unticked.delete(key)
      else this.unticked.add(key)
      this.renderButton()
    })
    const text = el('div', '', el('div', 'muted', folder ? `${folder}/${oldName}` : oldName), el('div', '', newName))
    if (beside.length) text.append(el('div', 'note muted', `With ${beside.join(', ')}`))
    if (conflict) text.append(el('div', 'note warn', conflict))
    return el('li', '', el('label', '', tick, text))
  }

  /** The files to rename. */
  private ticked(): string[] {
    const changes = this.preview?.changes ?? []
    return changes.filter(({ key, conflict }) => !conflict && !this.unticked.has(key)).map(({ key }) => key)
  }

  private renderButton(): void {
    const { length } = this.ticked()
    this.applyButton.disabled = !length
    this.applyButton.textContent = this.preview ? `Rename ${files(length)}` : 'Rename'
  }

  private async apply(): Promise<void> {
    const keys = this.ticked()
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
    this.list.replaceChildren(...outcome.notes.map((note) => el('li', '', note)))
  }

  private setApplying(applying: boolean): void {
    this.applying = applying
    for (const control of [this.title, this.year, this.closeButton]) control.disabled = applying
    for (const tick of this.list.querySelectorAll('input')) tick.disabled = true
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
