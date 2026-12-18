import { invoke } from '@tauri-apps/api/core'
import { openFlyout, type FlyoutEntry, type Point } from '../shared/flyout'
import type { Action, Entry } from '../shared/types'
import { isOffline, type Item } from './library'

/** What opens the tools over a file, by the tools' ids. */
export type ToolRunners = Record<string, (entry: Entry) => void>

/** A tool for a file, as the app offers it. */
interface Offer {
  id: string
  label: string
  /** Why it can't run now. */
  problem?: string
}

/** What can be done to a file besides the usual: its tools, then the custom actions. */
export async function toolMenu({ entry, source }: Item, runners: ToolRunners = {}): Promise<FlyoutEntry[]> {
  const away = isOffline(source)
  const [offers, actions] = await Promise.all([
    invoke<Offer[]>('file_tools', { key: entry.key }).catch((): Offer[] => []),
    invoke<Action[]>('actions').catch((): Action[] => []),
  ])
  // A tool needs the dialog for its options.
  const tools = offers.filter(({ id }) => runners[id]).map(({ id, label, problem }) => ({
    label: `${label}…`,
    note: problem,
    run: () => runners[id](entry),
    disabled: away || !!problem,
  }))
  const own = actions.map(({ id, name }) => ({
    label: name,
    run: () => void invoke('run_action', { id, key: entry.key }).catch(console.error),
    disabled: away,
  }))
  return [...tools, ...(tools.length && own.length ? ['separator' as const] : []), ...own]
}

/** Opens the menu over a file: `entries`, then its tools and custom actions. */
export async function openFileMenu(item: Item, at: Point, entries: FlyoutEntry[], runners: ToolRunners): Promise<void> {
  const tools = await toolMenu(item, runners)
  openFlyout(at, [...entries, ...(tools.length ? ['separator' as const] : []), ...tools])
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
