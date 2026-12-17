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

/** Opens the menu over a section's file: the section's items, then its custom actions. */
export async function openFileMenu(
  mediaType: MediaType,
  { entry, source }: Item,
  at: Point,
  items: MenuItem[],
): Promise<void> {
  const away = isOffline(source)
  const actions = await invoke<Action[]>('actions', { mediaType }).catch((): Action[] => [])
  const entries: FlyoutEntry[] = items
    .filter(({ mediaOnly }) => !mediaOnly || entry.kind === 'media')
    .map(({ label, run, items, offline }) => ({
      label,
      run: () => run?.(entry),
      items: items && (() => items(entry)),
      disabled: away && !offline,
    }))
  if (actions.length) entries.push('separator')
  for (const { id, name } of actions) {
    entries.push({
      label: name,
      run: () => void invoke('run_action', { mediaType, id, key: entry.key }).catch(console.error),
      disabled: away,
    })
  }
  openFlyout(at, entries)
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
