import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { el, whenReleased } from '../shared/dom'
import type { FlyoutEntry, Point } from '../shared/flyout'
import { EDIT_TAGS, isOn } from '../shared/modules'
import type { AskedFile, Entry, Source, Target } from '../shared/types'
import { fileDetails } from './detail'
import { DetailsPane } from './details'
import { openFileMenu, openFolderMenu, openWithMenu, type ToolRunners } from './file-menu'
import { buildItems, isInside, isOffline, isPlayable, sourceNames, type Item } from './library'
import { FileList } from './list'
import { NetworkDialog } from './network-dialog'
import { EDIT_TRACKS, EditTracksDialog } from './edit-tracks'
import { RenameDialog } from './rename'
import './style.css'

/** Coming back to the window rescans the folders, but not more often than this. */
const RESCAN_AFTER = 60_000

const isVideo = ({ kind }: Entry): boolean => kind === 'video'
const hasName = (entry: Entry): boolean => isVideo(entry) || entry.tags

interface PageOptions {
  /** Opens the agent for the files; `what` says which they are. */
  ask: (what: string, entries: Entry[]) => void
  /** Has the agent find places in the catalogs for the files. */
  put: (what: string, entries: Entry[]) => void
  /** Hears that a tool has started. */
  onToolStarted: () => void
  /** Hears which added folder is open, if one is. */
  onPlace: (source?: Source) => void
  /** Hears of the added folders, with their names, when they change. */
  onFolders: (sources: Source[], names: Map<string, string>) => void
}

/** The page with the media files: the list, and the details of one beside it. */
export class MediaPage {
  readonly element = el('div', 'library-view')
  private readonly list: FileList
  private readonly details: DetailsPane
  private readonly rename = new RenameDialog(() => this.rescan())
  private readonly network = new NetworkDialog()
  private readonly editTracks = new EditTracksDialog(() => this.options.onToolStarted())
  /** What opens the tools, by their ids. */
  private readonly tools: ToolRunners = {
    [EDIT_TRACKS]: (what, entries, isFolder) => this.editTracks.show(what, entries, isFolder),
  }
  private readonly options: PageOptions
  private items: Item[] = []
  /** The folders as last shown. */
  private folders: Source[] = []
  /** The key of a file to show as soon as the list has it. */
  private wanted: string | null = null
  private shown = ''
  private latest = 0
  private scanned = -Infinity

  constructor(options: PageOptions) {
    this.options = options
    this.details = new DetailsPane({
      open: (entry) => this.open(entry),
      load: (entry) =>
        fileDetails(entry, {
          onSaved: () => this.tagsSaved(entry),
          onFailed: (why) => void this.list.run(() => Promise.reject(why)),
        }),
      tools: this.tools,
      onClose: () => this.list.select(null),
    })
    this.list = new FileList({
      onSelect: (item) => void this.showDetails(item),
      onContextMenu: (item, at) => void openFileMenu(item, at, this.fileMenu(item), this.tools),
      onFolderMenu: (source, folder, at) => void this.openFolderMenu(source, folder, at),
      onPlace: options.onPlace,
      onAddNetworkFolder: () => this.network.show(),
    })
    this.element.append(this.list.element, this.details.element, this.rename.element, this.network.element, this.editTracks.element)
    // Listening first: a change during the first read is then not missed.
    listen('library-changed', () => this.refreshNow()).then(() => this.refreshNow(), console.error)
    this.rescan()
    window.addEventListener('focus', () => {
      if (performance.now() - this.scanned > RESCAN_AFTER) this.rescan()
    })
  }

  /** Shows the list of the added folders, or what is in the one with this id. */
  show(sourceId?: string): void {
    this.wanted = null
    this.element.hidden = false
    this.details.hide()
    this.rename.hide()
    this.network.hide()
    this.editTracks.hide()
    this.list.open(this.folders.find(({ id }) => id === sourceId))
  }

  hide(): void {
    this.element.hidden = true
  }

  /** Looks for changes in the folders. */
  rescan(): void {
    this.scanned = performance.now()
    void invoke('rescan').catch(console.error)
  }

  /** Shows one file with its details, or says why it can't. */
  showFile(file: AskedFile): void {
    if (file.found === 'listed') {
      this.wanted = file.key
      this.refreshNow()
      return
    }
    this.list.notFound(file, async (path) => {
      const { id } = await invoke<Source>('add_source', { path })
      this.wanted = `${id}:${file.name}`
      await this.refresh()
      // Not there after all: it mustn't turn up later out of the blue.
      this.wanted = null
    })
  }

  private open({ key }: Entry): void {
    void invoke('open_file', { key }).catch(console.error)
  }

  private async showDetails(item: Item): Promise<void> {
    this.list.select(item.entry.key)
    await this.details.show(item)
  }

  private async editTags(item: Item): Promise<void> {
    await this.showDetails(item)
    this.details.editTags(item.entry)
  }

  /** The file has other tags now, and with them another size and time. */
  private tagsSaved({ key }: Entry): void {
    const item = this.items.find(({ entry }) => entry.key === key)
    if (item && this.details.key === key) void this.details.show(item)
    this.rescan()
  }

  private fileMenu(item: Item): FlyoutEntry[] {
    const { entry } = item
    const { key, sourceId, name } = entry
    const away = isOffline(item.source)
    const targets: Target[] = [{ kind: 'file', key }]
    return [
      { label: 'Open', run: () => this.open(entry), disabled: away },
      { label: 'Open with', run: () => {}, items: () => openWithMenu(entry), disabled: away },
      { label: 'Details', run: () => void this.showDetails(item) },
      'separator',
      ...(entry.tags && isOn(EDIT_TAGS) ? [{ label: 'Edit tags', run: () => void this.editTags(item), disabled: away }] : []),
      ...(hasName(entry) ? [{ label: 'Rename…', run: () => this.rename.show(name, [entry]), disabled: away }] : []),
      ...(hasName(entry) ? [{ label: 'Put into a catalog…', run: () => this.options.put(name, [entry]), disabled: away }] : []),
      ...(hasName(entry) ? [{ label: 'Ask the agent…', run: () => this.options.ask(name, [entry]), disabled: away }] : []),
      ...(hasName(entry) ? ['separator' as const] : []),
      { label: 'Copy to', run: () => {}, items: async () => this.copyMenu(targets, sourceId), disabled: away },
      { label: 'Delete', run: () => this.remove(targets), disabled: away },
    ]
  }

  private openFolderMenu(source: Source, folder: string[], at: Point): Promise<void> {
    const targets: Target[] = [{ kind: 'folder', sourceId: source.id, folder: folder.join('/') }]
    const away = isOffline(source)
    const within = this.items.filter((item) => item.source.id === source.id && isInside(item, folder))
    const entries = within.map(({ entry }) => entry)
    const named = within.filter(isPlayable).map(({ entry }) => entry)
    const name = folder[folder.length - 1]
    const menu = [
      { label: 'Rename files…', run: () => this.rename.show(`the files in ${name}`, named), disabled: away || !named.length },
      { label: 'Put into a catalog…', run: () => this.options.put(name, named), disabled: away || !named.length },
      { label: 'Ask the agent…', run: () => this.options.ask(name, named), disabled: away || !named.length },
      { label: 'Copy to', run: () => {}, items: async () => this.copyMenu(targets, source.id), disabled: away },
      { label: 'Delete', run: () => this.remove(targets), disabled: away },
    ]
    return openFolderMenu(name, entries.filter(isVideo), away, at, menu, this.tools)
  }

  /** Copies to a folder picked in one of the added folders, but the one the targets are `from`, or anywhere. */
  private copyMenu(targets: Target[], from: string): FlyoutEntry[] {
    const copy = (to: string | null) => () => void this.list.run(() => invoke('copy_to', { targets, to }))
    const names = sourceNames(this.folders)
    const others = this.folders.filter((source) => source.id !== from && !isOffline(source))
    return [
      ...others.map(({ id }) => ({ label: `${names.get(id)}…`, run: copy(id) })),
      ...(others.length ? ['separator' as const] : []),
      { label: 'Another folder…', run: copy(null) },
    ]
  }

  private remove(targets: Target[]): void {
    void this.list.run(() => invoke('delete_files', { targets }))
  }

  private refreshNow(): void {
    void this.refresh().catch(console.error)
  }

  private async refresh(): Promise<void> {
    const turn = ++this.latest
    const [sources, entries] = await Promise.all([invoke<Source[]>('sources'), invoke<Entry[]>('entries')])
    await whenReleased()
    // A later read overtook this one.
    if (turn !== this.latest) return
    const now = JSON.stringify([sources, entries])
    if (now !== this.shown) {
      this.shown = now
      this.folders = sources
      const names = sourceNames(sources)
      this.items = buildItems(entries, sources, names)
      this.list.update(this.items, sources, names)
      this.options.onFolders(sources, names)
      this.details.update(this.items)
    }
    const item = this.items.find(({ entry }) => entry.key === this.wanted)
    if (!item) return
    this.wanted = null
    this.list.reveal(item)
    void this.showDetails(item)
  }
}
