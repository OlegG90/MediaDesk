import { invoke } from '@tauri-apps/api/core'
import { attempt, el, find } from '../shared/dom'
import type { Outcome } from '../shared/types'
import type { NameTemplates } from './templates'

/** The module that arranges series. */
export const ARRANGE_SERIES = 'arrange-series'

/** An episode and where it goes. */
interface Episode {
  key: string
  name: string
  old: string
  along: number
  /** Why it keeps its name though the episodes are renamed. */
  unnamed?: string
  conflict?: string
}

/** What arranging a folder would do, as the app plans it. */
interface Plan {
  id: number
  own: boolean
  folders: { way: string[]; fresh: boolean[]; episodes: Episode[] }[]
  left: { name: string; why: string }[]
  unchanged: number
}

const TEMPLATE = `
  <h2>Arrange series</h2>
  <form autocomplete="off">
    <p class="where muted"></p>
    <ul class="changes arrange-tree"></ul>
    <p class="summary muted"></p>
    <label class="arrange-rename"><input type="checkbox" class="rename" /> <span></span></label>
    <p class="note muted">Folders are named by the template for series in System › Catalogs. Subtitles and sound tracks go along; nothing is written over, and the move can be undone.</p>
    <p class="error" hidden></p>
    <p class="dialog-buttons">
      <button type="submit" class="apply primary"></button>
      <button type="button" class="undo" hidden>Undo</button>
      <button type="button" class="close"></button>
    </p>
  </form>
`

/** `1 episode`, `2 episodes`. */
const episodes = (count: number): string => `${count} ${count === 1 ? 'episode' : 'episodes'}`

/** The dialog that lays out the episodes in a folder into folders of their series and seasons, in place. */
export class ArrangeDialog {
  readonly element = document.createElement('section')
  private readonly where: HTMLElement
  private readonly tree: HTMLElement
  private readonly summary: HTMLElement
  private readonly rename: HTMLInputElement
  private readonly error: HTMLElement
  private readonly applyButton: HTMLButtonElement
  private readonly undoButton: HTMLButtonElement
  private readonly closeButton: HTMLButtonElement
  private sourceId = ''
  private folder = ''
  private plan: Plan | null = null
  private readonly unticked = new Set<string>()
  /** Counts what the dialog was asked, so that a late answer to an earlier question is dropped. */
  private turn = 0
  private busy = false
  private readonly onChanged: () => void

  constructor(onChanged: () => void) {
    this.onChanged = onChanged
    this.element.className = 'dialog arrange-dialog'
    this.element.hidden = true
    this.element.setAttribute('role', 'dialog')
    this.element.setAttribute('aria-label', 'Arrange series')
    this.element.innerHTML = TEMPLATE
    this.where = find(this.element, '.where')
    this.tree = find(this.element, '.arrange-tree')
    this.summary = find(this.element, '.summary')
    this.rename = find<HTMLInputElement>(this.element, '.rename')
    this.error = find(this.element, '.error')
    this.applyButton = find<HTMLButtonElement>(this.element, '.apply')
    this.undoButton = find<HTMLButtonElement>(this.element, '.undo')
    this.closeButton = find<HTMLButtonElement>(this.element, '.close')
    this.closeButton.addEventListener('click', () => this.hide())
    this.undoButton.addEventListener('click', () => void this.undo())
    this.rename.addEventListener('change', () => void this.load())
    this.element.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') this.hide()
    })
    find(this.element, 'form').addEventListener('submit', (event) => {
      event.preventDefault()
      void this.apply()
    })
  }

  /** Opens the dialog over a folder of a source, `/`-separated. */
  show(sourceId: string, folder: string): void {
    if (this.busy) return
    this.sourceId = sourceId
    this.folder = folder
    this.unticked.clear()
    this.rename.checked = true
    this.rename.disabled = false
    this.applyButton.hidden = false
    this.undoButton.hidden = true
    this.closeButton.textContent = 'Cancel'
    this.where.textContent = ''
    this.element.hidden = false
    this.closeButton.focus()
    const label = find(this.element, '.arrange-rename span')
    label.textContent = 'Also rename the episodes'
    invoke<NameTemplates>('name_templates').then(({ episode }) => (label.textContent = `Also rename the episodes: ${episode}`), console.error)
    void this.load()
  }

  hide(): void {
    if (this.busy) return
    this.turn++
    this.element.hidden = true
  }

  private get name(): string {
    return this.folder.split('/').pop() ?? ''
  }

  private async load(): Promise<void> {
    const turn = ++this.turn
    this.plan = null
    this.renderButton()
    await attempt(this.error, async () => {
      const args = { sourceId: this.sourceId, folder: this.folder, rename: this.rename.checked }
      const plan = await invoke<Plan>('arrange_preview', args)
      if (turn !== this.turn) return
      this.plan = plan
      this.render(plan)
    })
  }

  private render({ own, folders, left, unchanged }: Plan): void {
    this.where.textContent = own
      ? `The folder ${this.name} is the series’ own: its seasons are made inside it.`
      : `In ${this.name}: each series gets a folder of its own, with its seasons inside.`
    const rows: HTMLElement[] = []
    if (own) rows.push(this.header(`${this.name} (this folder)`, 0, false))
    let before: string[] = []
    for (const { way, fresh, episodes } of folders) {
      // A folder is shown once, above all that go into it.
      const same = way.findIndex((name, i) => name !== before[i])
      way.forEach((name, i) => {
        if (same >= 0 && i >= same) rows.push(this.header(name, i + (own ? 1 : 0), fresh[i]))
      })
      before = way
      rows.push(...episodes.map((episode) => this.row(episode, way.length + (own ? 1 : 0))))
    }
    if (left.length) {
      rows.push(el('li', 'arrange-left-title', 'Left as they are'))
      rows.push(...left.map(({ name, why }) => el('li', '', el('div', '', name, el('div', 'note muted', why)))))
    }
    this.tree.replaceChildren(...rows)
    const count = folders.reduce((sum, folder) => sum + folder.episodes.length, 0)
    this.summary.textContent = !count && !left.length && !unchanged ? 'There are no videos in this folder.' : unchanged ? `${episodes(unchanged)} in place already.` : ''
    this.renderButton()
  }

  private header(name: string, depth: number, fresh: boolean): HTMLElement {
    const mark = el('span', `arrange-mark${fresh ? ' fresh' : ''}`, fresh ? 'New' : 'There already')
    const row = el('li', 'arrange-folder', name, ' ', mark)
    row.style.paddingInlineStart = `${depth * 16 + 4}px`
    return row
  }

  private row({ key, name, old, along, unnamed, conflict }: Episode, depth: number): HTMLElement {
    const tick = el('input')
    tick.type = 'checkbox'
    tick.checked = !conflict && !this.unticked.has(key)
    tick.disabled = conflict !== undefined
    tick.addEventListener('change', () => {
      if (tick.checked) this.unticked.delete(key)
      else this.unticked.add(key)
      this.renderButton()
    })
    const text = el('div', '', name)
    if (old !== name) text.append(el('div', 'note muted', `now ${old}`))
    if (unnamed) text.append(el('div', 'note muted', `Keeps its name: ${unnamed}`))
    if (along) text.append(el('div', 'note muted', along === 1 ? 'A file beside it goes with it.' : `${along} files beside it go with it.`))
    if (conflict) text.append(el('div', 'note warn', conflict))
    const row = el('li', '', el('label', '', tick, text))
    row.style.paddingInlineStart = `${depth * 16 + 4}px`
    return row
  }

  /** The episodes ticked. */
  private ticked(): string[] {
    const all = this.plan?.folders.flatMap(({ episodes }) => episodes) ?? []
    return all.filter(({ key, conflict }) => !conflict && !this.unticked.has(key)).map(({ key }) => key)
  }

  private renderButton(): void {
    const count = this.ticked().length
    this.applyButton.disabled = !count || this.busy
    this.applyButton.textContent = count ? `Move ${episodes(count)}` : 'Nothing to move'
  }

  private async apply(): Promise<void> {
    const keys = this.ticked()
    if (!this.plan || !keys.length) return
    const { id } = this.plan
    this.plan = null
    this.setBusy(true)
    let outcome: Outcome | undefined
    await attempt(this.error, async () => {
      outcome = await invoke<Outcome>('arrange_apply', { id, keys })
    })
    this.setBusy(false)
    this.onChanged()
    if (!outcome) {
      // The plan is used up: what is there now is shown again, under the trouble.
      const why = this.error.textContent
      await this.load()
      if (this.error.hidden) [this.error.textContent, this.error.hidden] = [why, false]
      return
    }
    this.applyButton.hidden = true
    this.rename.disabled = true
    this.closeButton.textContent = 'Close'
    this.showOutcome(`${episodes(outcome.done)} moved.`, outcome)
    this.undoButton.hidden = !outcome.done
  }

  private async undo(): Promise<void> {
    this.setBusy(true)
    let outcome: Outcome | undefined
    await attempt(this.error, async () => {
      outcome = await invoke<Outcome>('arrange_undo')
    })
    this.setBusy(false)
    this.onChanged()
    this.rename.disabled = true
    this.undoButton.hidden = true
    if (outcome) this.showOutcome(`${episodes(outcome.done)} back where they were.`, outcome)
  }

  private showOutcome(done: string, { notes }: Outcome): void {
    this.where.textContent = ''
    this.summary.textContent = notes.length ? `${done} Not done:` : done
    this.tree.replaceChildren(...notes.map((note) => el('li', '', note)))
  }

  private setBusy(busy: boolean): void {
    this.busy = busy
    for (const control of [this.closeButton, this.undoButton, this.rename]) control.disabled = busy
    for (const tick of this.tree.querySelectorAll('input')) tick.disabled = true
    this.renderButton()
  }
}
