import { invoke } from '@tauri-apps/api/core'
import { attempt, button, card, el, keep, kept, redraw, whenReleased } from './shared/dom'
import { icon } from './shared/icons'

/** Another program the app runs. */
interface Program {
  id: string
  label: string
  /** What is off without it. */
  without: string
  /** It only makes something better. */
  optional: boolean
  /** Where it was found. */
  path?: string
  /** The path from the settings. */
  configured?: string
}

const DISMISSED = 'programs.dismissed'
const isList = (value: unknown): value is string[] => Array.isArray(value)

/**
 * The programs the app runs: a list for the settings, where each can be
 * chosen, and a notice for the top of the window about those that are missing.
 */
export class Programs {
  readonly settings = el('div')
  readonly notice = el('div', 'notice')
  private readonly error = el('p', 'error')
  private readonly rows = el('ul', 'cards')
  private turn = 0

  /** `openSettings` shows the page with `settings`; `onChange` hears which program is elsewhere now. */
  constructor(
    private readonly openSettings: () => void,
    private readonly onChange: (id: string) => void,
  ) {
    this.error.hidden = this.settings.hidden = this.notice.hidden = true
    this.notice.setAttribute('role', 'status')
    this.settings.append(this.error, this.rows)
  }

  /** Looks for the programs again. */
  async load(): Promise<void> {
    const turn = ++this.turn
    const programs = await invoke<Program[]>('programs').catch((): Program[] => [])
    await whenReleased()
    // Asked again in the meantime: that answer is the newer one.
    if (turn !== this.turn) return
    redraw(this.rows, programs.map((program) => this.row(program)), (element) => element.dataset.id)
    this.settings.hidden = !programs.length
    this.notify(programs)
  }

  private row({ id, label, without, optional, path, configured }: Program): HTMLElement {
    const set = async (to: string | null): Promise<void> => {
      await invoke('set_program', { id, path: to })
      this.onChange(id)
      await this.load()
    }
    const choose = button('', ['Choose…'], () => {
      void attempt(this.error, async () => {
        const picked = await invoke<string | null>('pick_program', { label })
        if (picked) await set(picked)
      })
    })
    choose.dataset.id = `choose ${id}`
    const reset = button('quiet', ['Find by itself'], () => void attempt(this.error, () => set(null)))
    const note = el('div', 'note muted', path ?? `Not found. ${without}`)
    if (!path && !optional) note.className = 'note error'
    // The path in the settings leads nowhere, and another one was found.
    if (configured && !path?.toLowerCase().startsWith(configured.toLowerCase())) {
      note.append(el('div', '', `Nothing is at ${configured}`))
    }
    return card(label, note, ...(configured ? [reset] : []), choose)
  }

  /** Says what is off; once closed, only when something else is missing too. */
  private notify(programs: Program[]): void {
    const missing = programs.filter(({ path, optional }) => !path && !optional)
    // One that was found again is news the next time it is gone.
    const isFound = (dismissed: string): boolean => programs.some(({ id, path }) => id === dismissed && !!path)
    const dismissed = kept(DISMISSED, [], isList).filter((id) => !isFound(id))
    keep(DISMISSED, dismissed)
    this.notice.hidden = missing.every(({ id }) => dismissed.includes(id))
    const text = el('div', 'grow', el('b', '', 'Some features are off.'))
    for (const { label, without } of missing) text.append(el('div', '', `${label} wasn't found. ${without}`))
    const close = button('quiet icon-only', [icon('close')], () => {
      keep(DISMISSED, [...new Set([...dismissed, ...missing.map(({ id }) => id)])])
      this.notice.hidden = true
    })
    close.setAttribute('aria-label', 'Close')
    this.notice.replaceChildren(icon('warning'), text, button('', ['Open Programs'], this.openSettings), close)
  }
}
