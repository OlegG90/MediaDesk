import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { DetailsPane, type Details } from './details'
import { find, whenReleased } from './dom'
import { openFileMenu, openWithMenu, type MenuItem, type ToolRunners } from './file-menu'
import { openFlyout, type FlyoutEntry } from './flyout'
import { openLibrary } from './held'
import type { IconName } from './icons'
import { buildItems, isInside, isOffline, sourceNames, type Item } from './library'
import { FileList, type Nouns } from './list'
import type { NavItem } from './pane'
import { SectionSettings } from './settings'
import type { AskedFile, Entry, MediaType, Source, Target } from './types'

export type Page = 'library' | 'catalogs' | 'settings'

/** What makes a section its own. */
interface SectionOptions {
  media: MediaType
  label: string
  icon: IconName
  nouns: Nouns
  /** Reads a file for the details pane. */
  details: (entry: Entry) => Promise<Details>
  /** The menu's own items, after the common ones and above the custom actions. */
  menu?: MenuItem[]
  /** What opens the section's tools, by their ids. */
  tools?: ToolRunners
  /** Like `menu`, for a folder; `run` gets the folder's name and all the section's media in it. */
  folderMenu?: { label: string; run: (folder: string, entries: Entry[]) => void }[]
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
  /** Shows one file on the library page, with its details, or says why it can't. */
  showFile(file: AskedFile): void
  /** Reads the file's details again if they are open, for a section that changed it. */
  reloadDetails(entry: Entry): void
}

const TEMPLATE = `
  <section class="held-view page" hidden></section>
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
  const { media, label, nouns } = options
  container.innerHTML = TEMPLATE
  container.hidden = true
  const heldView = find(container, '.held-view')
  const libraryView = find(container, '.library-view')
  const catalogsView = find(container, '.catalogs-view')
  const settingsView = find(container, '.settings-view')
  find(catalogsView, 'h1').textContent = `${label} catalogs`
  find(settingsView, 'h1').textContent = `${label} settings`
  if (options.settings) settingsView.append(options.settings)

  let items: Item[] = []
  /** The section's folders as last shown. */
  let folders: Source[] = []

  const open = ({ key }: Entry): void =>
    void invoke('open_file', { mediaType: media, key }).catch(console.error)

  /** Copies to a folder picked in one of the section's folders, but the one the targets are `from`, or anywhere. */
  const copyMenu = (targets: Target[], from: string): FlyoutEntry[] => {
    const copy = (to: string | null) => () =>
      void list.run(() => invoke('copy_to', { mediaType: media, targets, to }))
    const names = sourceNames(folders)
    const within = folders.filter((source) => source.id !== from && !isOffline(source))
    return [
      ...within.map(({ id }) => ({ label: `${names.get(id)}…`, run: copy(id) })),
      ...(within.length ? ['separator' as const] : []),
      { label: 'Another folder…', run: copy(null) },
    ]
  }
  const remove = (targets: Target[]): void =>
    void list.run(() => invoke('delete_files', { mediaType: media, targets }))

  const details = new DetailsPane({
    media,
    open,
    load: options.details,
    tools: options.tools,
    onClose: () => list.select(null),
  })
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
        { label: 'Copy to', items: async ({ key, sourceId }) => copyMenu([{ kind: 'file', key }], sourceId) },
        { label: 'Delete', run: ({ key }) => remove([{ kind: 'file', key }]) },
      ], options.tools),
    onFolderMenu: (source, folder, at) => {
      const targets: Target[] = [{ kind: 'folder', sourceId: source.id, folder: folder.join('/') }]
      const away = isOffline(source)
      const within = items.filter((item) => item.source.id === source.id && item.entry.kind === 'media' && isInside(item, folder))
      const entries = within.map(({ entry }) => entry)
      openFlyout(at, [
        ...(options.folderMenu ?? []).map(({ label, run }) => ({
          label,
          run: () => run(folder[folder.length - 1], entries),
          disabled: away || !entries.length,
        })),
        { label: 'Copy to', run: () => {}, items: async () => copyMenu(targets, source.id), disabled: away },
        { label: 'Delete', run: () => remove(targets), disabled: away },
      ])
    },
  })
  libraryView.append(list.element, details.element)
  const settings = new SectionSettings(find(container, '.common'), media)

  /** A file to show as soon as the list has it. */
  let wanted: string | null = null
  function showWanted(): void {
    const item = items.find(({ entry }) => entry.key === wanted)
    if (!item) return
    wanted = null
    list.reveal(item)
    showDetails(item)
  }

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
    if (sourcesNow !== shownSources || entriesNow !== shownEntries) {
      shownSources = sourcesNow
      shownEntries = entriesNow
      folders = sources
      items = buildItems(entries, sources)
      list.update(items, sources)
      details.update(items)
    }
    showWanted()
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

  const opened = openLibrary(
    heldView,
    {
      label,
      open: () => invoke<string | null>('open_section', { mediaType: media }),
      takeOver: () => invoke('take_over_section', { mediaType: media }),
    },
    (open) => {
      isOpen = open
      showPage()
      if (!open) return
      // Listening first: a change during the first read is then not missed.
      listen<MediaType>('section-changed', ({ payload }) => {
        if (payload === media) refreshNow()
      }).then(refreshNow, console.error)
      rescan()
    },
  )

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
      wanted = null
      container.hidden = false
      showPage()
    },
    hide() {
      container.hidden = true
    },
    showFile(file) {
      if (file.found === 'listed') {
        wanted = file.key
        refreshNow()
        return
      }
      list.notFound(file, async (path) => {
        const { id } = await invoke<Source>('add_source', { mediaType: media, path })
        wanted = `${id}:${file.name}`
        await refresh()
        // Not there after all: it mustn't turn up later out of the blue.
        wanted = null
      })
    },
    reloadDetails({ key }) {
      const item = items.find(({ entry }) => entry.key === key)
      if (item && details.key === key) void details.show(item)
    },
  }
}
