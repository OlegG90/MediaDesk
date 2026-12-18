import { invoke } from '@tauri-apps/api/core'
import { attempt, button, card, el, keep, kept, redraw, whenReleased } from './dom'
import { icon } from './icons'
import type { MediaType } from './types'

/** Another program the app runs. */
export interface Program {
  id: string
  label: string
  /** What is different without it. */
  without: string
  /** Worth a word at the start when it is missing. */
  needed: boolean
  /** What to know about choosing another one. */
  note?: string
  /** Where it was found. */
  path?: string
  /** The path from the settings. */
  configured?: string
}

/** Programs that are kept in one place. */
export interface ProgramList {
  list: () => Promise<Program[]>
  set: (id: string, path: string | null) => Promise<unknown>
}

/** The programs of a section. */
export const sectionPrograms = (mediaType: MediaType): ProgramList => ({
  list: () => invoke<Program[]>('programs', { mediaType }),
  set: async (id, path) => {
    await invoke('set_program', { mediaType, id, path })
    // What couldn't be read without it can be now.
    void invoke('rescan', { mediaType }).catch(console.error)
  },
})

const DISMISSED = 'programs.dismissed'
const isList = (value: unknown): value is string[] => Array.isArray(value)

/**
 * The programs the app runs: a list for the settings, where each can be
 * chosen, and a notice for the top of the window about those that are missing.
 */
export class Programs {
  readonly settings = el('div')
  readonly notice = el('div', 'notice')
  private readonly lists: ProgramList[]
  private readonly error = el('p', 'error')
  private readonly rows = el('ul', 'cards')
  private turn = 0

  /** `openSettings` shows the page with `settings`. */
  constructor(private readonly openSettings: () => void, ...lists: ProgramList[]) {
    this.lists = lists
    this.error.hidden = this.settings.hidden = this.notice.hidden = true
    this.notice.setAttribute('role', 'status')
    this.settings.append(el('h2', '', 'Programs'), this.error, this.rows)
  }

  /** Looks for the programs again. */
  async load(): Promise<void> {
    const turn = ++this.turn
    const found = await Promise.all(
      this.lists.map(async (from) => {
        // A section another app has open can't be asked.
        const programs = await from.list().catch((): Program[] => [])
        return programs.map((program) => ({ program, from }))
      }),
    )
    await whenReleased()
    // Asked again in the meantime: that answer is the newer one.
    if (turn !== this.turn) return
    const all = found.flat()
    redraw(this.rows, all.map(({ program, from }) => this.row(program, from)), (element) => element.dataset.id)
    this.settings.hidden = !all.length
    this.notify(all.map(({ program }) => program))
  }

  private row({ id, label, without, needed, path, configured, note: hint }: Program, from: ProgramList): HTMLElement {
    const set = async (to: string | null): Promise<void> => {
      await from.set(id, to)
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
    if (!path && needed) note.className = 'note error'
    // The path in the settings leads nowhere, and another one was found.
    if (configured && !path?.toLowerCase().startsWith(configured.toLowerCase())) {
      note.append(el('div', '', `Nothing is at ${configured}`))
    }
    if (hint) note.append(el('div', 'muted', hint))
    return card(label, note, ...(configured ? [reset] : []), choose)
  }

  /** Says what is off; once closed, only when something else is missing too. */
  private notify(programs: Program[]): void {
    const missing = programs.filter(({ needed, path }) => needed && !path)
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
    this.notice.replaceChildren(icon('warning'), text, button('', ['Settings'], this.openSettings), close)
  }
}
