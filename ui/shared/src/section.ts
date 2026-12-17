import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { DetailsPane, type Details } from './details'
import { attempt, find, whenReleased } from './dom'
import { openFileMenu, openWithMenu, type MenuItem } from './file-menu'
import type { IconName } from './icons'
import { buildItems, type Item } from './library'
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
  /** Reads a file for the details pane. */
  details: (entry: Entry) => Promise<Details>
  /** The menu's own items, after the common ones and above the custom actions. */
  menu?: MenuItem[]
  /** Markup below the actions in the settings. */
  settings?: HTMLElement
  /** Runs each time a page is shown, before it loads. */
  onShow?: () => void
}

/** A mounted section, as the shell drives it. */
export interface SectionView {
  readonly media: MediaType
  readonly label: string
  readonly icon: IconName
  /** The section's pages for the navigation pane; their ids are `Page`s. */
  readonly pages: NavItem[]
  /** Ends once the section is open here: until then another app may have it. */
  readonly opened: Promise<void>
  /** Adds what belongs to the app around the section to the end of its settings. */
  addSettings(...elements: HTMLElement[]): void
  /** Looks for changes in the section's folders. */
  rescan(): void
  show(page: Page): void
  hide(): void
  /** Reads the file's details again if they are open, for a section that changed it. */
  reloadDetails(entry: Entry): void
}

const TEMPLATE = `
  <section class="held-view page" hidden>
    <h1></h1>
    <p class="why"></p>
    <p class="error" hidden></p>
    <p><button type="button" class="primary"></button></p>
  </section>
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
  const heldView = find(container, '.held-view')
  const libraryView = find(container, '.library-view')
  const catalogsView = find(container, '.catalogs-view')
  const settingsView = find(container, '.settings-view')
  find(heldView, 'h1').textContent = label
  find(catalogsView, 'h1').textContent = `${label} catalogs`
  find(settingsView, 'h1').textContent = `${label} settings`
  if (options.settings) settingsView.append(options.settings)

  let items: Item[] = []

  const details = new DetailsPane({ open, load: options.details, onClose: () => list.select(null) })
  const showDetails = (item: Item): void => {
    void details.show(item)
    list.select(item.entry.key)
  }
  const list = new FileList({
    media,
    icon: options.icon,
    nouns,
    onSelect: showDetails,
    onContextMenu: (item, at) =>
      void openFileMenu(media, item, at, [
        { label: 'Open', run: open },
        { label: 'Open with', items: (entry) => openWithMenu(media, entry) },
        { label: 'Details', run: () => showDetails(item), offline: true },
        ...(options.menu ?? []),
      ]),
  })
  libraryView.append(list.element, details.element)
  const settings = new SectionSettings(find(container, '.common'), media)

  let shownSources = ''
  let shownEntries = ''
  let latest = 0
  async function refresh(): Promise<void> {
    const turn = ++latest
    const [sources, entries] = await Promise.all([
      invoke<Source[]>('sources', { mediaType: media }),
      invoke<Entry[]>('entries', { mediaType: media }),
    ])
    await whenReleased()
    // A later read overtook this one.
    if (turn !== latest) return
    const [sourcesNow, entriesNow] = [JSON.stringify(sources), JSON.stringify(entries)]
    if (sourcesNow === shownSources && entriesNow === shownEntries) return
    shownSources = sourcesNow
    shownEntries = entriesNow
    items = buildItems(entries, sources)
    list.update(items, sources)
    details.update(items)
  }
  const refreshNow = (): void => void refresh().catch(console.error)
  const rescan = (): void => void invoke('rescan', { mediaType: media }).catch(console.error)

  let page: Page = 'library'
  /** Whether the section is open here; undefined until the first answer. */
  let isOpen: boolean | undefined
  function showPage(): void {
    heldView.hidden = isOpen !== false
    libraryView.hidden = !isOpen || page !== 'library'
    catalogsView.hidden = !isOpen || page !== 'catalogs'
    settingsView.hidden = !isOpen || page !== 'settings'
    if (!isOpen) return
    details.hide()
    options.onShow?.()
    if (page === 'library') list.open()
    else if (page === 'settings') settings.refreshActions().catch(console.error)
  }

  const why = find(heldView, '.why')
  const heldError = find(heldView, '.error')
  const takeOver = find<HTMLButtonElement>(heldView, 'button')
  const opened = new Promise<void>((resolve) => {
    const setOpen = (open: boolean): void => {
      if (isOpen) return
      isOpen = open
      showPage()
      if (!open) return
      window.removeEventListener('focus', tryOpen)
      resolve()
      // Listening first: a change during the first read is then not missed.
      listen<MediaType>('library-changed', ({ payload }) => {
        if (payload === media) refreshNow()
      }).then(refreshNow, console.error)
      rescan()
    }
    const tryOpen = (): void => {
      invoke<string | null>('open_section', { mediaType: media }).then(
        (holder) => {
          setOpen(holder === null)
          if (holder === null) return
          why.textContent = `${holder} is open and has the ${label} library. Only one app at a time can use it.`
          takeOver.textContent = `Close ${holder} and open ${label} here`
        },
        (error) => {
          why.textContent = `The ${label} library can't be opened: ${error}`
          takeOver.textContent = 'Try again'
          setOpen(false)
        },
      )
    }
    takeOver.addEventListener('click', () => {
      takeOver.disabled = true
      void attempt(heldError, async () => {
        await invoke('take_over_section', { mediaType: media })
        setOpen(true)
      }).finally(() => (takeOver.disabled = false))
    })
    // The other app may be closed by now.
    window.addEventListener('focus', tryOpen)
    tryOpen()
  })

  return {
    media,
    label,
    icon: options.icon,
    pages: [
      { id: 'library', label: nouns.all, icon: options.icon },
      { id: 'catalogs', label: 'Catalogs', icon: 'globe' },
      { id: 'settings', label: 'Settings', icon: 'settings' },
    ],
    opened,
    addSettings: (...elements) => settingsView.append(...elements),
    rescan: () => {
      // Opening scans by itself.
      if (isOpen) rescan()
    },
    show(shown) {
      page = shown
      container.hidden = false
      showPage()
    },
    hide() {
      container.hidden = true
    },
    reloadDetails({ key }) {
      const item = items.find(({ entry }) => entry.key === key)
      if (item && details.key === key) void details.show(item)
    },
  }
}
