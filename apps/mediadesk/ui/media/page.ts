import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { el, whenReleased } from '../shared/dom'
import type { FlyoutEntry, FlyoutItem, Point } from '../shared/flyout'
import { CHECK_BOOKS, EDIT_BOOK_TAGS, EDIT_TAGS, isOn } from '../shared/modules'
import type { AskedFile, Entry, Source, Target } from '../shared/types'
import { fileDetails } from './detail'
import { CheckBooksDialog } from './check-books'
import { CONVERT, ConvertDialog } from './convert'
import { DetailsPane } from './details'
import { openFileMenu, openFolderMenu, openWithMenu, type ToolRunners } from './file-menu'
import { FolderDialog } from './folder-dialog'
import { buildItems, isInside, isOffline, isPlayable, placeOf, sourceNames, type Item } from './library'
import { FileList } from './list'
import { NetworkDialog } from './network-dialog'
import { EDIT_TRACKS, EditTracksDialog } from './edit-tracks'
import { ArrangeDialog, ARRANGE_SERIES } from './arrange'
import { RenameDialog } from './rename'
import { filesOf, sourceOf, type Row } from './selection'
import './style.css'

/** Coming back to the window rescans the folders, but not more often than this. */
const RESCAN_AFTER = 60_000

const isVideo = ({ kind }: Entry): boolean => kind === 'video'
const isBook = ({ kind }: Entry): boolean => kind === 'book'
const hasName = (entry: Entry): boolean => isVideo(entry) || entry.tags

interface PageOptions {
  /** Opens the agent for the files; `what` says which they are. */
  ask: (what: string, entries: Entry[]) => void
  /** Has the agent find places in the catalogs for the files. */
  put: (what: string, entries: Entry[]) => void
  /** Brings the details in sight. */
  revealDetails: () => void
  /** Hears that a tool has started. */
  onToolStarted: () => void
  /** Hears which added folder is open, if one is. */
  onPlace: (source?: Source) => void
  /** Hears of the added folders, with their names, when they change. */
  onFolders: (sources: Source[], names: Map<string, string>) => void
}

/** The page with the media files. The details of the one chosen go to the right panel. */
export class MediaPage {
  readonly element = el('div', 'library-view')
  private readonly list: FileList
  readonly details: DetailsPane
  private readonly rename = new RenameDialog(() => this.rescan())
  private readonly arrange = new ArrangeDialog(() => this.rescan())
  private readonly network = new NetworkDialog()
  private readonly newFolder = new FolderDialog()
  private readonly editTracks = new EditTracksDialog(() => this.options.onToolStarted())
  private readonly convert = new ConvertDialog(() => this.options.onToolStarted())
  private readonly checkBooks = new CheckBooksDialog({
    onStarted: () => this.options.onToolStarted(),
    onFailed: (why) => void this.list.run(() => Promise.reject(why)),
    onSaved: (entry) => this.tagsSaved(entry),
  })
  private readonly dialogs = [this.rename, this.arrange, this.network, this.newFolder, this.editTracks, this.convert, this.checkBooks]
  /** What opens the tools and the checks, by their ids. */
  private readonly tools: ToolRunners = {
    [EDIT_TRACKS]: (what, entries, isFolder) => this.editTracks.show(what, entries, isFolder),
    [CONVERT]: (what, entries, isFolder) => this.convert.show(what, entries, isFolder),
    [CHECK_BOOKS]: (what, entries, isFolder) => this.checkBooks.show(what, entries, isFolder),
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
      onClear: () => this.list.detailsClosed(),
    })
    this.list = new FileList({
      onSelect: (item) => void this.choose(item),
      onContextMenu: (item, at) => void openFileMenu(item, at, this.fileMenu(item), this.tools),
      selectionMenu: (rows) => this.selectionMenu(rows),
      onNewFolder: (source, at) => this.showNewFolder(source, at),
      onFolderMenu: (source, folder, at) => {
        // The folder is chosen now, not the file shown.
        this.details.clear()
        void this.openFolderMenu(source, folder, at)
      },
      onPlace: options.onPlace,
      onAddNetworkFolder: () => this.network.show(),
    })
    this.element.append(this.list.element)
    // The details offer the tools beside the other pages too.
    document.body.append(...this.dialogs.map(({ element }) => element))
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
    this.details.clear()
    this.hideDialogs()
    this.list.open(this.folders.find(({ id }) => id === sourceId))
  }

  hide(): void {
    this.element.hidden = true
    this.hideDialogs()
  }

  private hideDialogs(): void {
    for (const dialog of this.dialogs) dialog.hide()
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

  /** Marks the file as the one chosen; the details follow, in sight or not. */
  private async choose(item: Item): Promise<void> {
    this.list.select(item.entry.key)
    await this.details.show(item)
  }

  private async showDetails(item: Item): Promise<void> {
    this.options.revealDetails()
    await this.choose(item)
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
    const canEdit = (entry.tags && isOn(EDIT_TAGS)) || (isBook(entry) && isOn(EDIT_BOOK_TAGS))
    return [
      { label: 'Open', run: () => this.open(entry), disabled: away },
      { label: 'Open with', run: () => {}, items: () => openWithMenu(entry), disabled: away },
      { label: 'Details', run: () => void this.showDetails(item) },
      'separator',
      ...(canEdit ? [{ label: 'Edit tags', run: () => void this.editTags(item), disabled: away }] : []),
      ...(hasName(entry) ? [{ label: 'Rename…', run: () => this.rename.show(name, [entry]), disabled: away }] : []),
      ...(hasName(entry) ? [{ label: 'Put into a catalog…', run: () => this.options.put(name, [entry]), disabled: away }] : []),
      ...(hasName(entry) ? [{ label: 'Ask the agent…', run: () => this.options.ask(name, [entry]), disabled: away }] : []),
      ...(hasName(entry) || canEdit ? ['separator' as const] : []),
      ...this.carryMenu(targets, sourceId, away),
    ]
  }

  /** What can be done with the files and folders ticked in the list. */
  private selectionMenu(rows: Row[]): FlyoutItem[] {
    const targets = rows.map((row): Target =>
      'item' in row
        ? { kind: 'file', key: row.item.entry.key }
        : { kind: 'folder', sourceId: row.folder.source.id, folder: row.folder.path.join('/') },
    )
    const from = new Set(rows.map((row) => sourceOf(row).id))
    const files = filesOf(rows).map(({ entry }) => entry)
    const [named, books] = [files.filter(hasName), files.filter(isBook)]
    const what = (chosen: Entry[]): string => (chosen.length === 1 ? chosen[0].name : 'the selection')
    return [
      { label: 'Ask the agent…', run: () => this.options.ask(what(named), named), disabled: !named.length },
      { label: 'Check…', run: () => this.checkBooks.show(what(books), books, books.length > 1), hidden: !books.length || !isOn(CHECK_BOOKS) },
      ...this.carryMenu(targets, from.size === 1 ? [...from][0] : null, false, () => void this.list.done(rows)),
    ]
  }

  private showNewFolder(source: Source, at: string[]): void {
    this.newFolder.show(source, at, this.placeIn(source, at))
  }

  /** Where a folder of a source is, in words. */
  private placeIn(source: Source, at: string[]): string {
    return placeOf(sourceNames(this.folders).get(source.id) ?? source.path, at)
  }

  /** Copying, moving and deleting. `from` is the added folder the targets are in, if it is one; `then` runs once all of it is done. */
  private carryMenu(targets: Target[], from: string | null, away: boolean, then?: () => void): FlyoutItem[] {
    const run = (command: string, args: object) => () =>
      void this.list.run(async () => {
        if (await invoke<boolean>(command, { targets, ...args })) then?.()
      })
    const folders = async (command: string): Promise<FlyoutEntry[]> => {
      const names = sourceNames(this.folders)
      const others = this.folders.filter((source) => source.id !== from && !isOffline(source))
      return [
        ...others.map(({ id, path }) => ({ label: names.get(id) ?? path, run: run(command, { to: id }) })),
        ...(others.length ? ['separator' as const] : []),
        { label: 'Another folder…', run: run(command, { to: null }) },
      ]
    }
    return [
      { label: 'Copy to', run: () => {}, items: () => folders('copy_to'), disabled: away },
      { label: 'Move to', run: () => {}, items: () => folders('move_to'), disabled: away },
      { label: 'Delete', run: run('delete_files', {}), disabled: away },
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
      ...(isOn(ARRANGE_SERIES) ? [{ label: 'Arrange series…', run: () => this.arrange.show(source.id, folder.join('/')), disabled: away || !entries.some(isVideo) }] : []),
      { label: 'Put into a catalog…', run: () => this.options.put(name, named), disabled: away || !named.length },
      { label: 'Ask the agent…', run: () => this.options.ask(name, named), disabled: away || !named.length },
      { label: 'Rename folder…', run: () => this.newFolder.rename(source, folder, this.placeIn(source, folder.slice(0, -1))), disabled: away },
      { label: 'New folder…', run: () => this.showNewFolder(source, folder), disabled: away },
      ...this.carryMenu(targets, source.id, away),
    ]
    return openFolderMenu(name, entries.filter((entry) => isVideo(entry) || isBook(entry)), away, at, menu, this.tools)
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
