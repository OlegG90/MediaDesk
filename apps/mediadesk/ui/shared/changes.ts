import { el } from './dom'
import type { Change, Outcome, Preview } from './types'

/** `1 file`, `2 files`. */
export const files = (count: number): string => `${count} ${count === 1 ? 'file' : 'files'}`

/** The renames of a preview, old name and new, with a tick for each that can be applied. */
export class ChangeList {
  readonly element = el('ul', 'changes')
  private readonly onTick: () => void
  private changes: Change[] = []
  /** Kept from one preview to the next. */
  private readonly unticked = new Set<string>()

  constructor(onTick: () => void) {
    this.onTick = onTick
  }

  /** Shows a preview; `why` gives reasons for the new names, by the files' keys. */
  show({ changes, skipped }: Preview, why: Record<string, string> = {}): void {
    this.changes = changes
    this.element.replaceChildren(
      ...changes.map((change) => this.row(change, why[change.key])),
      ...skipped.map(({ name, why }) => el('li', '', el('div', '', name, el('div', 'note warn', why)))),
    )
  }

  /** The files to rename. */
  ticked(): string[] {
    return this.changes.filter(({ key, conflict }) => !conflict && !this.unticked.has(key)).map(({ key }) => key)
  }

  /** Empties the list and forgets what was unticked. */
  clear(): void {
    this.unticked.clear()
    this.showNone()
  }

  /** Empties the list. */
  showNone(): void {
    this.changes = []
    this.element.replaceChildren()
  }

  /** The ticks can't be changed any more. */
  lock(): void {
    for (const tick of this.element.querySelectorAll('input')) tick.disabled = true
  }

  /** Shows what wasn't done in place of the renames. */
  showNotes({ notes }: Outcome): void {
    this.changes = []
    this.element.replaceChildren(...notes.map((note) => el('li', '', note)))
  }

  private row({ key, folder, oldName, newName, beside, conflict }: Change, why?: string): HTMLElement {
    const tick = el('input')
    tick.type = 'checkbox'
    tick.checked = !conflict && !this.unticked.has(key)
    tick.disabled = conflict !== undefined
    tick.addEventListener('change', () => {
      if (tick.checked) this.unticked.delete(key)
      else this.unticked.add(key)
      this.onTick()
    })
    const text = el('div', '', el('div', 'muted', folder ? `${folder}/${oldName}` : oldName), el('div', '', newName))
    if (beside.length) text.append(el('div', 'note muted', `With ${beside.join(', ')}`))
    if (why) text.append(el('div', 'note muted', why))
    if (conflict) text.append(el('div', 'note warn', conflict))
    return el('li', '', el('label', '', tick, text))
  }
}
