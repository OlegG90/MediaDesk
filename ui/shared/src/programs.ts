import { invoke } from '@tauri-apps/api/core'
import { attempt, button, card, el, keep, kept, redraw } from './dom'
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
    // Asked again in the meantime: that answer is the newer one.
    if (turn !== this.turn) return
    const all = found.flat()
    redraw(this.rows, all.map(({ program, from }) => this.row(program, from)), (element) => element.dataset.id)
    this.settings.hidden = !all.length
    this.notify(all.map(({ program }) => program).filter(({ needed, path }) => needed && !path))
  }

  private row({ id, label, without, needed, path, configured }: Program, from: ProgramList): HTMLElement {
    const set = (to: string | null) =>
      attempt(this.error, async () => {
        await from.set(id, to)
        await this.load()
      })
    const choose = button('', ['Choose…'], () => {
      void attempt(this.error, async () => {
        const picked = await invoke<string | null>('pick_program', { label })
        if (picked) await set(picked)
      })
    })
    choose.dataset.id = `choose ${id}`
    const reset = button('quiet', ['Find by itself'], () => void set(null))
    const note = el('div', 'note muted', path ?? `Not found. ${without}`)
    if (!path && needed) note.className = 'note error'
    // The path in the settings leads nowhere, and another one was found.
    if (configured && !path?.toLowerCase().startsWith(configured.toLowerCase())) {
      note.append(el('div', '', `Nothing is at ${configured}`))
    }
    return card(label, note, ...(configured ? [reset] : []), choose)
  }

  /** Says what is off; once closed, only when something else is missing too. */
  private notify(missing: Program[]): void {
    const dismissed = kept(DISMISSED, [], isList)
    this.notice.hidden = missing.every(({ id }) => dismissed.includes(id))
    const text = el('div', 'grow', el('b', '', 'Some features are off.'))
    for (const { label, without } of missing) text.append(el('div', '', `${label} wasn't found. ${without}`))
    const close = button('quiet icon-only', [icon('close')], () => {
      keep(DISMISSED, missing.map(({ id }) => id))
      this.notice.hidden = true
    })
    close.setAttribute('aria-label', 'Close')
    this.notice.replaceChildren(icon('warning'), text, button('', ['Settings'], this.openSettings), close)
  }
}
