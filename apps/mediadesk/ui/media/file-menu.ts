import { invoke } from '@tauri-apps/api/core'
import { openFlyout, type FlyoutEntry, type FlyoutItem, type Point } from '../shared/flyout'
import type { Action, Entry } from '../shared/types'
import { CHECK_BOOKS, isOn } from '../shared/modules'
import { isOffline, type Item } from './library'
import { counted, type Subject } from './subject'

/** What opens the tools and the checks, by their ids. */
export type ToolRunners = Record<string, (subject: Subject) => void>

/** A tool for some files, as the app offers it. */
interface Offer {
  id: string
  label: string
  /** The files it is for. */
  keys: string[]
  /** Why it can't run now. */
  problem?: string
}

/** Whether some tool or check may be for the file. */
export const hasTools = ({ kind }: Entry): boolean => kind === 'video' || (kind === 'book' && isOn(CHECK_BOOKS))

/** The tools and the checks for a file, or with `many` for the files in a folder or a selection. `what` names it. */
async function tools(
  what: string, entries: Entry[], many: boolean, away: boolean, runners: ToolRunners,
): Promise<FlyoutItem[]> {
  const offers = await invoke<Offer[]>('file_tools', { keys: entries.map(({ key }) => key) }).catch((): Offer[] => [])
  const item = (id: string, label: string, isFor: (entry: Entry) => boolean, problem?: string): FlyoutItem => {
    const its = entries.filter(isFor)
    return {
      label: `${label}…`,
      note: problem ?? (many ? counted(its) : undefined),
      run: () => runners[id]({ what, entries: its, many, others: entries.filter((entry) => !isFor(entry)) }),
      disabled: away || !!problem,
    }
  }
  // A tool needs the dialog for its options.
  const own = offers.filter(({ id }) => runners[id]).map(({ id, label, keys, problem }) => {
    const its = new Set(keys)
    return item(id, label, ({ key }) => its.has(key), problem)
  })
  const isBook = ({ kind }: Entry): boolean => kind === 'book'
  return entries.some(isBook) && isOn(CHECK_BOOKS) ? [...own, item(CHECK_BOOKS, 'Check', isBook)] : own
}

/** The tools for what is ticked. */
export async function selectionTools(entries: Entry[], runners: ToolRunners): Promise<FlyoutEntry[]> {
  const many = entries.length > 1
  const own = await tools(many ? 'the selection' : entries[0].name, entries, many, false, runners)
  return own.length ? own : [{ label: 'No tools for these files', run: () => {}, disabled: true }]
}

/** Counts the menus asked for: one still waiting for its tools gives way to a later one. */
let latest = 0
// So does one when something else is clicked meanwhile.
window.addEventListener('pointerdown', () => latest++, { capture: true })

/** Opens the menu over a folder: `menu`, then the tools for the files in it. */
export async function openFolderMenu(
  name: string, entries: Entry[], away: boolean, at: Point, menu: FlyoutEntry[], runners: ToolRunners,
): Promise<void> {
  const turn = ++latest
  const own = entries.some(hasTools) ? await tools(name, entries, true, away, runners) : []
  if (turn !== latest) return
  openFlyout(at, [...menu, ...(own.length ? ['separator' as const] : []), ...own])
}

/** What can be done to a file besides the usual: its tools, then the custom actions. */
export async function toolMenu({ entry, source }: Item, runners: ToolRunners): Promise<FlyoutEntry[]> {
  const away = isOffline(source)
  const [offered, actions] = await Promise.all([
    tools(entry.name, [entry], false, away, runners),
    invoke<Action[]>('actions').catch((): Action[] => []),
  ])
  const own = actions.map(({ id, name }) => ({
    label: name,
    run: () => void invoke('run_action', { id, key: entry.key }).catch(console.error),
    disabled: away,
  }))
  return [...offered, ...(offered.length && own.length ? ['separator' as const] : []), ...own]
}

/** Opens the menu over a file: `entries`, then its tools and custom actions. */
export async function openFileMenu(item: Item, at: Point, entries: FlyoutEntry[], runners: ToolRunners): Promise<void> {
  const turn = ++latest
  const more = await toolMenu(item, runners)
  if (turn !== latest) return
  openFlyout(at, [...entries, ...(more.length ? ['separator' as const] : []), ...more])
}

interface App {
  id: string
  name: string
}

/** The apps Windows knows for the file, the last chosen one first, and Windows' own choice of others. */
export async function openWithMenu({ key }: Entry): Promise<FlyoutEntry[]> {
  const apps = await invoke<App[]>('apps', { key }).catch((error): App[] => {
    console.error(error)
    return []
  })
  return [
    ...apps.map(({ id, name }) => ({
      label: name,
      run: () => void invoke('open_with', { key, app: id }).catch(console.error),
    })),
    ...(apps.length ? ['separator' as const] : []),
    { label: 'Choose another app…', run: () => void invoke('choose_app', { key }).catch(console.error) },
  ]
}
