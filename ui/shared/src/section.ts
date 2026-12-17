import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { DetailsPane, type Details } from './details'
import { find, whenReleased } from './dom'
import { openFileMenu, openWithMenu, type MenuItem } from './file-menu'
import type { IconName } from './icons'
import { buildItems, isOffline, type Item } from './library'
import { FileList, type Nouns } from './list'
import type { NavItem } from './pane'
import { SectionSettings } from './settings'
import type { Entry, MediaType, Source } from './types'

export type Page = 'library' | 'catalogs' | 'settings'

/** What makes a section its own. */
interface SectionOptions {
  media: MediaType
  label: string
  icon: IconName
  nouns: Nouns
  open: (entry: Entry) => void
  /** Reads a file for the details pane; without it a click opens the file. */
  details?: (entry: Entry) => Promise<Details>
  /** The menu's own items, after the common ones and above the custom actions. */
  menu?: MenuItem[]
  /** Markup above the file list. */
  notice?: HTMLElement
  /** Markup below the actions in the settings. */
  settings?: HTMLElement
  /** Runs each time a page is shown, before it loads. */
  onShow?: (page: Page) => void
}

/** A mounted section, as the shell drives it. */
export interface SectionView {
  readonly label: string
  readonly icon: IconName
  /** The section's pages for the navigation pane; their ids are `Page`s. */
  readonly pages: NavItem[]
  show(page: Page): void
  hide(): void
  /** Reads the file's details again if they are open, for a section that changed it. */
  reloadDetails(entry: Entry): void
}

const TEMPLATE = `
  <div class="library-view"></div>
  <section class="catalogs-view page">
    <h1></h1>
    <p class="muted">Online catalogs are not implemented yet.</p>
  </section>
  <section class="settings-view page">
    <h1></h1>
    <div class="common"></div>
  </section>
`

/** Builds a section's pages in `container`, hidden until one is shown. */
export function mountSection(container: HTMLElement, options: SectionOptions): SectionView {
  const { media, label, nouns, open } = options
  container.innerHTML = TEMPLATE
  container.hidden = true
  const libraryView = find(container, '.library-view')
  const catalogsView = find(container, '.catalogs-view')
  const settingsView = find(container, '.settings-view')
  find(catalogsView, 'h1').textContent = `${label} catalogs`
  find(settingsView, 'h1').textContent = `${label} settings`
  if (options.settings) settingsView.append(options.settings)

  let items: Item[] = []

  const details =
    options.details && new DetailsPane({ open, load: options.details, onClose: () => list.select(null) })
  const showDetails = (item: Item): void => {
    void details?.show(item)
    list.select(item.entry.key)
  }
  const list = new FileList({
    media,
    icon: options.icon,
    nouns,
    onSelect: (item) => {
      if (details) showDetails(item)
      else if (!isOffline(item.source)) open(item.entry)
    },
    onContextMenu: (item, at) =>
      void openFileMenu(item, at, [
        { label: 'Open', run: open },
        // A section without details hands its files to one app.
        ...(details
          ? [
              { label: 'Open with', items: openWithMenu },
              { label: 'Details', run: () => showDetails(item), offline: true },
            ]
          : []),
        ...(options.menu ?? []),
      ]),
  })
  if (options.notice) list.element.prepend(options.notice)
  libraryView.append(list.element)
  if (details) libraryView.append(details.element)
  const settings = new SectionSettings(find(container, '.common'), media)

  let shownSources = ''
  let shownEntries = ''
  let latest = 0
  async function refresh(): Promise<void> {
    const turn = ++latest
    const [all, entries] = await Promise.all([
      invoke<Source[]>('sources'),
      invoke<Entry[]>('entries', { mediaType: media }),
    ])
    await whenReleased()
    // A later read overtook this one.
    if (turn !== latest) return
    const own = all.filter((source) => source.mediaType === media)
    const [sourcesNow, entriesNow] = [JSON.stringify(own), JSON.stringify(entries)]
    if (sourcesNow === shownSources && entriesNow === shownEntries) return
    shownSources = sourcesNow
    shownEntries = entriesNow
    items = buildItems(entries, own)
    list.update(items, own)
    details?.update(items)
  }
  const refreshNow = (): void => void refresh().catch(console.error)
  // Listening first: a change during the first read is then not missed.
  listen('library-changed', refreshNow).then(refreshNow, console.error)

  return {
    label,
    icon: options.icon,
    pages: [
      { id: 'library', label: nouns.all, icon: options.icon },
      { id: 'catalogs', label: 'Catalogs', icon: 'globe' },
      { id: 'settings', label: 'Settings', icon: 'settings' },
    ],
    show(page) {
      container.hidden = false
      libraryView.hidden = page !== 'library'
      catalogsView.hidden = page !== 'catalogs'
      settingsView.hidden = page !== 'settings'
      details?.hide()
      options.onShow?.(page)
      if (page === 'library') list.open()
      else if (page === 'settings') settings.refreshActions().catch(console.error)
    },
    hide() {
      container.hidden = true
    },
    reloadDetails({ key }) {
      const item = items.find(({ entry }) => entry.key === key)
      if (item && details?.key === key) void details.show(item)
    },
  }
}
