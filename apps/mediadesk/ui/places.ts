import { invoke } from '@tauri-apps/api/core'
import { files } from './shared/changes'
import { attempt, button, el, redraw } from './shared/dom'
import type { Outcome } from './shared/types'

/** Where a file is to go. */
interface Place {
  catalog: string
  library: string
  /** The folders below the library; a fresh one will be made. */
  way: { name: string; fresh: boolean }[]
}

interface Row {
  key: string
  name: string
  /** The subtitles and sound tracks that go along. */
  beside: string[]
  /** There is none when the agent found none. */
  place: Place | null
  why: string
  /** The library has it already, under another name. */
  already: boolean
  /** Why it can't be put there. */
  conflict: string | null
}

/** Places for the selected files, as the agent proposes them. */
export interface Plan {
  id: number
  rows: Row[]
}

export interface Progress {
  name: string
  percent: number
}

/** The dialog with the places the agent found: each can be changed, and the ticked files are moved. */
export class PlacesDialog {
  readonly element = el('section', 'dialog places-dialog')
  private readonly heading = el('h2')
  private readonly list = el('ul', 'changes')
  private readonly keep = el('input')
  private readonly error = el('p', 'error')
  private readonly progress = el('p', 'note muted')
  private readonly go = button('primary', [], () => void this.apply())
  private readonly cancel = button('', ['Cancel'], () => this.stop())
  private readonly onDone: (outcome: Outcome | undefined, keep: boolean) => void
  private plan: Plan = { id: 0, rows: [] }
  /** What the user ticked or unticked, by the files' keys. */
  private readonly ticks = new Map<string, boolean>()
  private moving = false
  private choosing = false

  /** `onDone` hears what became of the files; nothing when the move failed as a whole. */
  constructor(onDone: (outcome: Outcome | undefined, keep: boolean) => void) {
    this.onDone = onDone
    this.keep.type = 'checkbox'
    this.keep.addEventListener('change', () => this.render())
    this.element.hidden = this.error.hidden = true
    this.element.setAttribute('role', 'dialog')
    this.progress.setAttribute('role', 'status')
    this.element.append(
      this.heading,
      el('p', 'muted', 'This is what the agent proposes. Nothing is moved until you say so.'),
      this.list,
      el('label', 'places-keep', this.keep, 'Keep a copy where they are now'),
      this.error,
      this.progress,
      el('p', 'dialog-buttons', this.go, this.cancel),
    )
    this.element.addEventListener('keydown', (event) => {
      if (event.key === 'Escape' && !this.moving) this.hide()
    })
  }

  /** Opens it with a plan of the agent's, in place of the one before. */
  show(plan: Plan): void {
    // The files being moved are of the plan before; the agent can be asked again.
    if (this.moving) return
    this.ticks.clear()
    this.keep.checked = false
    this.error.hidden = true
    this.plan = plan
    this.render()
    this.element.hidden = false
    // Not out of a message being written.
    const { activeElement } = document
    if (!(activeElement instanceof HTMLTextAreaElement && activeElement.value)) this.cancel.focus()
  }

  hide(): void {
    if (!this.moving) this.element.hidden = true
  }

  /** Shows how far the file being moved is. */
  hear({ name, percent }: Progress): void {
    if (this.moving) this.progress.textContent = `${name} · ${percent}%`
  }

  private isTicked(row: Row): boolean {
    return row.place !== null && !row.conflict && (this.ticks.get(row.key) ?? !row.already)
  }

  private render(): void {
    const { rows } = this.plan
    const title = rows.length === 1 ? `Put ${rows[0].name} into a catalog` : `Put ${files(rows.length)} into catalogs`
    this.heading.textContent = title
    this.element.setAttribute('aria-label', title)
    redraw(this.list, rows.map((row) => this.row(row)), (control) => control.dataset.id)
    this.renderButtons()
  }

  private renderButtons(): void {
    const { length } = this.plan.rows.filter((row) => this.isTicked(row))
    const [does, doing] = this.keep.checked ? ['Copy', 'Copying'] : ['Move', 'Moving']
    this.go.textContent = this.moving ? `${doing}…` : length ? `${does} ${files(length)}` : 'Nothing to move'
    this.go.disabled = this.moving || this.choosing || !length
    this.keep.disabled = this.moving
    this.cancel.textContent = this.moving ? 'Stop' : 'Cancel'
    this.cancel.disabled = this.choosing
    if (!this.moving) this.progress.textContent = ''
  }

  private row(row: Row): HTMLElement {
    const { key, name, beside, place, why, conflict } = row
    const tick = el('input')
    tick.type = 'checkbox'
    tick.checked = this.isTicked(row)
    tick.disabled = this.moving || !place || conflict !== null
    tick.dataset.id = `tick ${key}`
    tick.addEventListener('change', () => {
      this.ticks.set(key, tick.checked)
      this.renderButtons()
    })
    const text = el('div', '', el('div', tick.checked ? '' : 'muted', name))
    if (place) {
      const way = place.way.flatMap(({ name, fresh }) => [` › ${name}`, ...(fresh ? [el('span', 'mark', 'New')] : [])])
      text.append(el('div', 'places-way', `${place.catalog} › ${place.library}`, ...way))
    }
    if (beside.length) text.append(el('div', 'note muted', `With ${beside.join(', ')}`))
    if (why) text.append(el('div', 'note muted', why))
    if (conflict) text.append(el('div', 'note warn', conflict))
    const change = button('quiet', [place ? 'Change…' : 'Choose…'], () => void this.change(key))
    change.setAttribute('aria-label', `Choose another place for ${name}`)
    change.dataset.id = `change ${key}`
    change.disabled = this.moving || this.choosing
    return el('li', 'places-row', el('label', '', tick, text), change)
  }

  private async change(key: string): Promise<void> {
    const { id } = this.plan
    this.choosing = true
    this.render()
    await attempt(this.error, async () => {
      const plan = await invoke<Plan | null>('place_change', { id, key })
      // The agent may have made another plan meanwhile.
      if (!plan || this.plan.id !== id) return
      this.plan = plan
      this.ticks.set(key, true)
    })
    this.choosing = false
    this.render()
  }

  /** Cancel closes the dialog; while files are moved it stops that. */
  private stop(): void {
    if (this.moving) void invoke('place_stop').catch(console.error)
    else this.hide()
  }

  private async apply(): Promise<void> {
    const { id, rows } = this.plan
    const keys = rows.filter((row) => this.isTicked(row)).map(({ key }) => key)
    const keep = this.keep.checked
    this.moving = true
    this.render()
    let outcome: Outcome | undefined
    await attempt(this.error, async () => {
      outcome = await invoke<Outcome>('place_apply', { id, keys, keep })
    })
    this.moving = false
    this.render()
    if (outcome) this.hide()
    this.onDone(outcome, keep)
  }
}
