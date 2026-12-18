import { invoke } from '@tauri-apps/api/core'
import { openFlyout, type FlyoutEntry, type Point } from './flyout'
import { isOffline, type Item } from './library'
import type { Action, Entry, MediaType } from './types'

export interface MenuItem {
  label: string
  run?: (entry: Entry) => void
  /** Opens a submenu instead. */
  items?: (entry: Entry) => Promise<FlyoutEntry[]>
  /** Works without the file itself, so also while its folder is offline. */
  offline?: boolean
  /** Only for the section's own media, not for what lies beside it. */
  mediaOnly?: boolean
}

/** What opens a section's tools over a file, by the tools' ids. */
export type ToolRunners = Record<string, (entry: Entry) => void>

/** A tool for a file, as the app offers it. */
interface Offer {
  id: string
  label: string
  /** Why it can't run now. */
  problem?: string
}

/** What can be done to a file besides the section's own items: its tools, then its custom actions. */
export async function toolMenu(
  mediaType: MediaType,
  { entry, source }: Item,
  runners: ToolRunners = {},
): Promise<FlyoutEntry[]> {
  const away = isOffline(source)
  const [offers, actions] = await Promise.all([
    invoke<Offer[]>('file_tools', { mediaType, key: entry.key }).catch((): Offer[] => []),
    invoke<Action[]>('actions', { mediaType }).catch((): Action[] => []),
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
    run: () => void invoke('run_action', { mediaType, id, key: entry.key }).catch(console.error),
    disabled: away,
  }))
  return [...tools, ...(tools.length && own.length ? ['separator' as const] : []), ...own]
}

/** Opens the menu over a section's file: the section's items, then its tools and custom actions. */
export async function openFileMenu(
  mediaType: MediaType,
  item: Item,
  at: Point,
  items: MenuItem[],
  runners?: ToolRunners,
): Promise<void> {
  const { entry, source } = item
  const away = isOffline(source)
  const tools = await toolMenu(mediaType, item, runners)
  const entries: FlyoutEntry[] = items
    .filter(({ mediaOnly }) => !mediaOnly || entry.kind === 'media')
    .map(({ label, run, items, offline }) => ({
      label,
      run: () => run?.(entry),
      items: items && (() => items(entry)),
      disabled: away && !offline,
    }))
  openFlyout(at, [...entries, ...(tools.length ? ['separator' as const] : []), ...tools])
}

interface App {
  id: string
  name: string
}

/** The apps Windows knows for the file, the last chosen one first, and Windows' own choice of others. */
export async function openWithMenu(mediaType: MediaType, { key }: Entry): Promise<FlyoutEntry[]> {
  const apps = await invoke<App[]>('apps', { mediaType, key }).catch((error): App[] => {
    console.error(error)
    return []
  })
  return [
    ...apps.map(({ id, name }) => ({
      label: name,
      run: () => void invoke('open_with', { mediaType, key, app: id }).catch(console.error),
    })),
    ...(apps.length ? ['separator' as const] : []),
    { label: 'Choose another app…', run: () => void invoke('choose_app', { mediaType, key }).catch(console.error) },
  ]
}
