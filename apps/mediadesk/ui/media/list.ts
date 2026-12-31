import { invoke } from '@tauri-apps/api/core'
import { files as countFiles } from '../shared/changes'
import { attempt, button, el, keep, kept, redraw, whenReleased } from '../shared/dom'
import { openFlyout, type FlyoutEntry, type FlyoutItem, type Point } from '../shared/flyout'
import { formatDate, formatSize } from '../shared/format'
import { icon, type IconName } from '../shared/icons'
import { books } from './findings'
import {
  emptyIn,
  folderContents,
  isInside,
  isOffline,
  kindOf,
  placeOf,
  searchItems,
  sortItems,
  valuesOf,
  type Item,
  type SortKey,
} from './library'
import { folderPicture, readFolderPictures } from './folder-picture'
import { filesOf, isFolderKey, keyOf, Selection, type Folder, type Row } from './selection'
import { addFolder, rescan, signIn } from './sources'
import type { AskedFile, FileKind, Source } from '../shared/types'

type Layout = 'list' | 'icons'

/** How the files are shown, kept on this PC. */
interface ViewState {
  /** Leaves out what isn't media. */
  hideOther?: boolean
  sort: SortKey
  ascending: boolean
  /** A search through every folder and the folders themselves each have their own. */
  layouts: { all: Layout; folder: Layout }
}

const SORTS: Record<SortKey, string> = { name: 'Name', folder: 'Folder', date: 'Date modified', size: 'Size' }

const ICONS: Record<FileKind, IconName> = { video: 'video', audio: 'music', subtitles: 'subtitles', book: 'book', other: 'file' }

const KINDS: [FileKind, string][] = [['video', 'Video'], ['audio', 'Audio'], ['subtitles', 'Subtitles'], ['book', 'Books']]

const isLayout = (value: unknown): value is Layout => value === 'list' || value === 'icons'

function isViewState(value: unknown): value is ViewState {
  const { sort, layouts } = (value ?? {}) as Partial<ViewState>
  return sort !== undefined && Object.hasOwn(SORTS, sort) && isLayout(layouts?.all) && isLayout(layouts.folder)
}

/** What narrows the list: one value of one property. */
interface Filter {
  by: 'source' | 'kind' | 'ext' | 'codec'
  value: string
}

const ALL = 'All files'
const VIEW_KEY = 'view'

function passes(item: Item, { by, value }: Filter): boolean {
  if (by === 'source') return item.source.id === value
  if (by === 'kind') return item.entry.kind === value
  return item[by] === value
}

interface ListOptions {
  onSelect: (item: Item) => void
  onContextMenu: (item: Item, at: Point) => void
  /** What can be done with the files and folders ticked. */
  selectionMenu: (rows: Row[]) => FlyoutItem[]
  /** Makes a folder in the folder `at` of the source. */
  onNewFolder: (source: Source, at: string[]) => void
  /** A folder's menu; `folder` is its way down from the source. */
  onFolderMenu: (source: Source, folder: string[], at: Point) => void
  /** Another added folder is open now, or the list of them. */
  onPlace: (source?: Source) => void
  onAddNetworkFolder: () => void
}

/** The added folders, and the files of the one that is open, with search, filter, order and layout. */
export class FileList {
  readonly element = el('div', 'files')
  private readonly options: ListOptions
  private readonly view: ViewState
  private readonly search = el('input', 'search')
  private readonly filterButton: HTMLButtonElement
  private readonly sortButton: HTMLButtonElement
  private readonly layoutButton: HTMLButtonElement
  private readonly head = el('div', 'files-head')
  private readonly error = el('p', 'error')
  // Kept between redraws: each is off while what it started runs.
  private readonly rescanButton = button('rescan', ['Rescan'], () => void rescan(this.rescanButton))
  private readonly addButton = button('add-folder primary', ['Add folder…'], () => {
    void this.run(() => addFolder(this.addButton))
  })
  private readonly addNetworkButton = button('add-network', ['Add network folder…'], () => this.options.onAddNetworkFolder())
  /** About a file that isn't in the library. */
  private readonly offer = el('div')
  private readonly notices = el('div')
  private readonly selectButton: HTMLButtonElement
  /** What is ticked, and what can be done with it. */
  private readonly bar = el('div', 'selection-bar')
  private readonly count = el('span', 'grow')
  private readonly allButton = button('quiet', [], () => {
    if (this.ticked.isAll) this.ticked.clear()
    else this.ticked.all()
    this.showTicks()
  })
  private readonly commands: HTMLButtonElement[]
  private readonly newFolderButton = button('icon-only', [icon('newFolder')], () => {
    if (this.source) this.options.onNewFolder(this.source, this.at)
  })
  private readonly list = el('ul')
  private readonly empty = el('div', 'empty muted')

  /** In the order chosen. */
  private items: Item[] = []
  private sources: Source[] = []
  private names = new Map<string, string>()
  private loaded = false
  /** The source that is open; undefined shows the list of them. */
  private source: Source | undefined
  /** The folder open in the source. */
  private at: string[] = []
  private filter: Filter | undefined
  /** The key of the row chosen: the file whose details are open, or the folder whose menu was opened. */
  private selected: string | null = null
  private readonly ticked = new Selection()
  /** A click ticks a file instead of showing its details. */
  private selecting = false

  constructor(options: ListOptions) {
    this.options = options
    this.view = kept(
      VIEW_KEY,
      { sort: 'name', ascending: true, layouts: { all: 'list', folder: 'list' } },
      isViewState,
    )

    this.search.type = 'search'
    this.search.placeholder = 'Search name, folder, tags'
    this.search.setAttribute('aria-label', 'Search files')
    this.search.addEventListener('input', () => this.render())
    this.filterButton = button('', [], () => openFlyout(this.filterButton, this.filterMenu()))
    this.filterButton.title = 'Show'
    this.filterButton.setAttribute('aria-haspopup', 'menu')
    this.sortButton = button('', [], () => openFlyout(this.sortButton, this.sortMenu()))
    this.sortButton.title = 'Sort by'
    this.sortButton.setAttribute('aria-haspopup', 'menu')
    this.layoutButton = button('icon-only', [], () => {
      this.view.layouts[this.scope] = this.layout === 'list' ? 'icons' : 'list'
      this.viewChanged()
    })
    this.selectButton = button('', [icon('select'), 'Select'], () => this.setSelecting(!this.selecting))
    this.newFolderButton.title = 'New folder'
    this.newFolderButton.setAttribute('aria-label', 'New folder')
    this.commands = options.selectionMenu([]).map(({ label, items }, index) => {
      const command: HTMLButtonElement = button('', [label, ...(items ? [icon('down')] : [])], () => {
        const { run, items: load } = options.selectionMenu(this.ticked.rows)[index]
        if (load) void load().then((entries) => openFlyout(command, entries))
        else run()
      })
      if (items) command.setAttribute('aria-haspopup', 'menu')
      return command
    })
    this.count.setAttribute('role', 'status')
    this.bar.append(this.count, this.allButton, ...this.commands)
    this.bar.setAttribute('role', 'toolbar')
    this.bar.setAttribute('aria-label', 'Selected files and folders')
    window.addEventListener('keydown', (event) => this.onKey(event))
    void readFolderPictures().then((read) => {
      if (read && this.element.checkVisibility()) this.render()
    })
    this.error.hidden = true
    this.list.addEventListener('contextmenu', (event) => {
      const row = (event.target as HTMLElement).closest<HTMLElement>('[data-key], [data-folder]')
      if (!row) return
      const { left, top } = row.getBoundingClientRect()
      // The keyboard's menu key has no pointer to open at.
      const at = event.button === 2 ? { x: event.clientX, y: event.clientY } : { x: left + 24, y: top + 24 }
      const { key, folder } = row.dataset
      const item = key !== undefined && this.items.find(({ entry }) => entry.key === key)
      // The menu gives the focus back to it, not to the row of a menu before.
      row.focus({ preventScroll: true })
      // The menu is about what is marked, as in Explorer: the ticked rows, or this one alone, which is then chosen.
      if (this.selecting && this.ticked.has(row.dataset.tick ?? '')) openFlyout(at, options.selectionMenu(this.ticked.rows))
      else if (item) {
        this.endSelection()
        options.onSelect(item)
        options.onContextMenu(item, at)
      } else if (folder !== undefined && this.source) {
        this.endSelection()
        this.select(row.dataset.tick ?? null)
        options.onFolderMenu(this.source, [...this.at, folder], at)
      } else return
      event.preventDefault()
    })
    this.element.append(
      this.head,
      this.error,
      this.offer,
      el('div', 'toolbar', this.search, this.filterButton, this.sortButton, this.layoutButton, this.newFolderButton, this.selectButton),
      this.bar,
      this.notices,
      this.list,
      this.empty,
    )
  }

  /** Shows new data on the same page. */
  update(items: Item[], sources: Source[], names: Map<string, string>): void {
    this.items = this.sorted(items)
    this.sources = sources
    this.names = names
    const before = this.source
    this.source = sources.find(({ id }) => id === before?.id)
    if (before && !this.source) this.options.onPlace()
    this.loaded = true
    // Out of sight it waits: every page is drawn when it opens.
    if (this.element.checkVisibility()) this.render()
  }

  /** Goes to the list of folders, or into one of them. */
  open(source?: Source): void {
    this.source = source
    this.at = []
    // Its key says nothing of the source: another one may have a folder like it.
    if (this.selected !== null && isFolderKey(this.selected)) this.selected = null
    this.filter = undefined
    this.search.value = ''
    this.endSelection()
    this.error.hidden = true
    this.offer.replaceChildren()
    this.render()
    this.element.scrollTop = 0
    this.options.onPlace(source)
  }

  /** Goes to the folder the file is in, and scrolls to the file. */
  reveal({ entry, source, dirs }: Item): void {
    this.open(source)
    this.at = [...dirs]
    this.render()
    this.list.querySelector(`[data-key="${CSS.escape(entry.key)}"]`)?.scrollIntoView({ block: 'center' })
  }

  /** Says why a file isn't in the list, and offers to add its folder if that would help. */
  notFound(file: Exclude<AskedFile, { found: 'listed' }>, add: (folder: string) => Promise<void>): void {
    const why = {
      elsewhere: ' is not in the folders in Media.',
      unlisted: ' is in your folders, but the list leaves it out: hidden files are not listed.',
      unknown: " can't be looked for now: some of your folders didn't answer.",
    }[file.found]
    const notice = el('div', 'notice', icon('warning'), el('span', 'grow', el('b', '', file.name), why))
    notice.setAttribute('role', 'status')
    if (file.found === 'elsewhere') {
      const { folder } = file
      const accept = button('quiet', [`Add ${folder}`], () => {
        accept.disabled = true
        void this.run(() => add(folder)).finally(() => (accept.disabled = false))
      })
      notice.append(accept)
    }
    this.offer.replaceChildren(notice)
  }

  /** Marks the row chosen, a file or a folder. */
  select(key: string | null): void {
    this.selected = key
    for (const row of this.list.querySelectorAll<HTMLElement>('[data-tick]')) {
      row.classList.toggle('selected', row.dataset.tick === key)
    }
  }

  /** No file's details are open any more; a folder stays marked. */
  detailsClosed(): void {
    if (this.selected !== null && !isFolderKey(this.selected)) this.select(null)
  }

  /** Takes all ticks off, and shows details on a click again. */
  endSelection(): void {
    if (this.selecting) this.setSelecting(false)
  }

  /** Something was done with these rows: ends the selection, unless others were ticked meanwhile. */
  async done(rows: Row[]): Promise<void> {
    await whenReleased()
    if (this.ticked.isWithin(rows)) this.endSelection()
  }

  private setSelecting(on: boolean): void {
    this.selecting = on
    this.ticked.clear()
    if (!on && this.bar.contains(document.activeElement)) this.selectButton.focus()
    this.render()
  }

  /** A click on a row: with Ctrl or Shift it starts to select, as in Explorer; else `plain` runs. */
  private clicked(key: string, plain: () => void, { ctrlKey, shiftKey }: MouseEvent): void {
    if (!this.selecting && !ctrlKey && !shiftKey) {
      plain()
      return
    }
    if (!this.selecting) {
      this.setSelecting(true)
      // The row chosen counts as the first one.
      if (this.selected !== null && this.selected !== key) this.ticked.toggle(this.selected)
    }
    if (shiftKey) this.ticked.extend(key)
    else this.ticked.toggle(key)
    this.showTicks()
  }

  /** Ctrl+A ticks every row shown, Escape ends the selection. */
  private onKey(event: KeyboardEvent): void {
    const { target, key, code, ctrlKey, altKey, shiftKey } = event
    const isElsewhere =
      document.querySelector('.dialog:not([hidden]), .flyout') !== null ||
      (target instanceof Element && target.closest('input, textarea, .side, .dialog') !== null)
    if (isElsewhere || event.defaultPrevented || !this.element.checkVisibility() || this.selectButton.hidden) return
    if (key === 'Escape' && this.selecting) this.endSelection()
    else if (code === 'KeyA' && ctrlKey && !altKey && !shiftKey) {
      if (!this.selecting) this.setSelecting(true)
      this.ticked.all()
      this.showTicks()
    } else return
    event.preventDefault()
  }

  /** Shows the ticks and the bar, without drawing the files again. */
  private showTicks(): void {
    if (this.selecting) {
      for (const row of this.list.querySelectorAll<HTMLElement>('[data-tick]')) {
        row.setAttribute('aria-pressed', String(this.ticked.has(row.dataset.tick ?? '')))
      }
    }
    this.renderBar()
  }

  private renderBar(): void {
    this.selectButton.setAttribute('aria-pressed', String(this.selecting))
    this.bar.hidden = !this.selecting
    if (!this.selecting) return
    const { rows, isAll } = this.ticked
    const folders = rows.filter((row) => 'folder' in row).length
    const files = filesOf(rows)
    const size = formatSize(files.reduce((sum, { entry }) => sum + entry.size, 0))
    const counted = [...(folders ? [`${folders} ${folders === 1 ? 'folder' : 'folders'}`] : []), countFiles(files.length)]
    this.count.textContent = rows.length ? `${counted.join(', ')} · ${size}` : 'Tick files or folders'
    this.allButton.textContent = isAll ? 'Clear' : 'Select all'
    const entries = this.options.selectionMenu(rows)
    this.commands.forEach((command, index) => {
      command.disabled = !rows.length || !!entries[index].disabled
      command.hidden = !!entries[index].hidden
    })
  }

  private get scope(): 'all' | 'folder' {
    return this.source ? 'folder' : 'all'
  }

  private get layout(): Layout {
    return this.view.layouts[this.scope]
  }

  private nameOf(source: Source): string {
    return this.names.get(source.id) ?? source.path
  }

  /** The files of one source, or of all, without what is hidden. */
  private itemsOf(source?: Source): Item[] {
    const { hideOther } = this.view
    return this.items.filter(
      (item) => (!source || item.source === source) && !(hideOther && item.entry.kind === 'other'),
    )
  }

  /** The page's files before the search and the filter. */
  private pageItems(): Item[] {
    return this.itemsOf(this.source).filter((item) => isInside(item, this.at))
  }

  private found(): Item[] {
    return searchItems(this.pageItems(), this.search.value)
  }

  private sorted(items: Item[]): Item[] {
    return sortItems(items, this.view.sort, this.view.ascending)
  }

  private viewChanged(): void {
    keep(VIEW_KEY, this.view)
    this.items = this.sorted(this.items)
    this.render()
  }

  private render(): void {
    const { source, filter } = this
    // A folder that is gone gives way to the nearest one that isn't.
    while (this.at.length && !this.pageItems().length && !(source && emptyIn(source, this.at).length)) this.at.pop()
    this.renderHead()
    // A search looks in the folder and below it, so it lists files only.
    const searching = this.search.value.trim() !== ''
    const onSources = !source && !searching
    for (const control of [this.filterButton, this.sortButton, this.layoutButton, this.selectButton]) control.hidden = onSources
    this.search.hidden = !this.sources.length
    this.newFolderButton.hidden = !source || isOffline(source) || searching
    if (onSources) {
      this.filter = undefined
      this.selecting = false
      this.ticked.show([])
      this.renderBar()
      this.renderSources()
      return
    }

    const shown = filter ? this.found().filter((item) => passes(item, filter)) : this.found()
    this.renderToolbar(shown.length)
    this.renderNotices()
    // One without files has nothing that could pass the filter.
    const empty = source && !filter ? emptyIn(source, this.at) : []
    const { folders, files } = searching ? { folders: [], files: shown } : folderContents(shown, this.at, empty)
    // Folders have only a name to go by.
    if (this.view.sort === 'name' && !this.view.ascending) folders.reverse()
    // A ticked folder goes whole, with what the filter and the settings hide in it.
    const folderRows = source
      ? folders.map(([name, inside]) => {
          const path = [...this.at, name]
          const all = this.items.filter((item) => item.source === source && isInside(item, path))
          return { row: { folder: { source, path, inside: all } }, inside }
        })
      : []
    // Under a filter a folder holds more than is shown: only files are ticked then.
    const tickable = filter ? [] : folderRows.map(({ row }) => row)
    this.ticked.show([...tickable, ...files.map((item) => ({ item }))])
    this.list.className = `entries ${this.layout}${this.selecting ? ' selecting' : ''}`
    redraw(
      this.list,
      [
        ...folderRows.map(({ row, inside }) => this.folderRow(row, inside, !filter)),
        ...files.map((item) => this.fileRow(item)),
      ],
      (element) => element.dataset.tick,
    )
    this.renderBar()
    this.renderEmpty(!folders.length && !files.length)
  }

  private renderToolbar(count: number): void {
    const { view, filter } = this
    const shows = filter ? this.filterLabel(filter) : ALL
    this.filterButton.replaceChildren(shows, el('span', 'muted', String(count)), icon('down'))
    this.sortButton.replaceChildren(icon('sort'), `${SORTS[view.sort]} ${view.ascending ? '↑' : '↓'}`)
    const asList = this.layout === 'list'
    const other = asList ? 'Show icons' : 'Show as a list'
    this.layoutButton.replaceChildren(icon(asList ? 'grid' : 'list'))
    this.layoutButton.title = other
    this.layoutButton.setAttribute('aria-label', other)
  }

  /** Where one is: the way from the list of folders, or the list itself with what changes it. */
  private renderHead(): void {
    const { source } = this
    if (!source) {
      this.rescanButton.hidden = !this.sources.length
      redraw(this.head, [el('h1', 'grow', 'Media'), this.rescanButton, this.addNetworkButton, this.addButton], (e) => e.className)
      return
    }
    const trail = ['Media', this.nameOf(source), ...this.at]
    const parts = trail.flatMap((name, depth) => {
      const crumb = button('crumb', [name], () => {
        if (!depth) {
          this.open()
          return
        }
        this.at = this.at.slice(0, depth - 1)
        this.render()
      })
      if (depth === trail.length - 1) crumb.setAttribute('aria-current', 'page')
      return depth ? [icon('right'), crumb] : [crumb]
    })
    const crumbs = el('nav', 'crumbs', ...parts)
    crumbs.setAttribute('aria-label', 'Where in the folders')
    const path = el('span', 'crumbs-path muted', `${kindOf(source).label} · ${source.path}`)
    redraw(this.head, [crumbs, path], (element) => element.textContent ?? undefined)
  }

  private renderSources(): void {
    this.notices.replaceChildren()
    this.list.className = 'cards'
    redraw(
      this.list,
      this.sources.map((source) => this.sourceCard(source)),
      (element) => `${element.className} ${element.dataset.source}`,
    )
    this.empty.hidden = !this.loaded || this.sources.length > 0
    this.empty.replaceChildren(el('p', '', 'Add a folder to see its video, audio and subtitle files here.'))
  }

  private sourceCard(source: Source): HTMLElement {
    const { status, path, id } = source
    const kind = kindOf(source)
    const note = {
      available: this.countOf(this.itemsOf(source)),
      unavailable: status.signIn ? 'Needs a name and password. Its files are from the last scan.' : 'Offline. Its files are from the last scan.',
      unknown: 'Scanning…',
    }[status.state]
    const name = this.nameOf(source)
    const open = button(
      'source-open',
      [
        icon(kind.icon, kind.label),
        el(
          'span',
          'grow',
          el('span', 'source-name', name),
          el('span', 'note muted', path),
          el('span', `note ${isOffline(source) ? 'warn' : 'muted'}`, note),
        ),
        icon('right'),
      ],
      () => this.open(source),
    )
    if (status.reason) open.title = status.reason
    const remove = button('source-remove', ['Remove'], () => {
      void this.run(() => invoke('remove_source', { id }))
    })
    remove.title = 'Take the folder off this list. Its files stay where they are.'
    remove.setAttribute('aria-label', `Remove ${name} from the list`)
    const controls = [open, ...(status.signIn ? [this.signInButton(source)] : []), remove]
    for (const element of controls) element.dataset.source = id
    return el('li', 'card source', ...controls)
  }

  private signInButton({ id }: Source): HTMLButtonElement {
    const trigger = button('sign-in primary', ['Sign in…'], () => void this.run(() => signIn(id, trigger)))
    return trigger
  }

  /** How many files, e.g. `3 videos · 1 audio file · 2 other files`. */
  private countOf(items: Item[]): string {
    const count = (kind: FileKind): number => items.filter(({ entry }) => entry.kind === kind).length
    const [videos, audio, inBooks] = [count('video'), count('audio'), count('book')]
    const others = items.length - videos - audio - inBooks
    const parts = []
    if (videos) parts.push(`${videos} ${videos === 1 ? 'video' : 'videos'}`)
    if (audio) parts.push(`${audio} audio ${audio === 1 ? 'file' : 'files'}`)
    if (inBooks) parts.push(books(inBooks))
    if (others || !parts.length) parts.push(`${others} ${parts.length ? 'other ' : ''}${others === 1 ? 'file' : 'files'}`)
    return parts.join(' · ')
  }

  /** Runs a change; a failure shows above the list. */
  async run(change: () => Promise<unknown>): Promise<void> {
    await attempt(this.error, change)
    if (!this.error.hidden) this.error.scrollIntoView({ block: 'nearest' })
  }

  private renderNotices(): void {
    const offline = (this.source ? [this.source] : this.sources).filter(isOffline)
    this.notices.replaceChildren(
      ...offline.map((source) => {
        const { path, status } = source
        const why = status.signIn ? 'needs a name and password' : 'is offline'
        const text = el('span', 'grow', el('b', '', `${path} ${why}.`), ' Its files are from the last scan.')
        if (status.reason) text.title = status.reason
        const again = status.signIn ? this.signInButton(source) : button('quiet', ['Rescan'], () => void rescan(again))
        const notice = el('div', 'notice', icon('warning'), text, again)
        notice.setAttribute('role', 'status')
        return notice
      }),
    )
  }

  private renderEmpty(empty: boolean): void {
    this.empty.hidden = !empty || !this.loaded
    const narrowed = this.filter !== undefined || this.search.value.trim() !== ''
    this.empty.replaceChildren(el('p', '', narrowed ? 'No files match.' : 'No files here.'))
  }

  private filterLabel({ by, value }: Filter): string {
    if (by === 'source') return this.names.get(value) ?? ''
    if (by === 'kind') return KINDS.find(([kind]) => kind === value)?.[1] ?? ''
    return value
  }

  private filterMenu(): FlyoutEntry[] {
    const page = this.pageItems()
    const found = this.found()
    const option = (filter?: Filter): FlyoutEntry => ({
      label: filter ? this.filterLabel(filter) : ALL,
      checked: this.filter?.by === filter?.by && this.filter?.value === filter?.value,
      count: filter ? found.filter((item) => passes(item, filter)).length : found.length,
      run: () => {
        this.filter = filter
        this.render()
      },
    })
    const group = (heading: string, by: Filter['by'], values: string[]): FlyoutEntry[] =>
      values.length ? [{ heading }, ...values.map((value) => option({ by, value }))] : []
    const { view } = this
    const hide: FlyoutEntry = {
      label: 'Hide non-media files',
      checked: view.hideOther === true,
      toggle: true,
      run: () => {
        view.hideOther = !view.hideOther
        // What it narrowed to may be hidden now.
        this.filter = undefined
        this.viewChanged()
      },
    }
    const kinds = KINDS.filter(([kind]) => page.some(({ entry }) => entry.kind === kind))
    const hasOther = view.hideOther || page.some(({ entry }) => entry.kind === 'other')
    return [
      option(),
      ...(this.source ? [] : group('Folder', 'source', [...this.names.keys()])),
      ...group('Kind', 'kind', kinds.map(([kind]) => kind)),
      ...group('Format', 'ext', valuesOf(page, 'ext')),
      ...group('Video codec', 'codec', valuesOf(page.filter(({ entry }) => entry.kind === 'video'), 'codec')),
      ...(hasOther ? ['separator' as const, hide] : []),
    ]
  }

  private sortMenu(): FlyoutEntry[] {
    const { view } = this
    const option = (label: string, checked: boolean, change: Partial<ViewState>): FlyoutEntry => ({
      label,
      checked,
      run: () => {
        Object.assign(view, change)
        this.viewChanged()
      },
    })
    return [
      ...(Object.keys(SORTS) as SortKey[]).map((sort) => option(SORTS[sort], view.sort === sort, { sort })),
      { heading: 'Order' },
      option('Ascending', view.ascending, { ascending: true }),
      option('Descending', !view.ascending, { ascending: false }),
    ]
  }

  /** A folder's row; `inside` are the files in it that are shown. */
  private folderRow(row: { folder: Folder }, inside: Item[], canTick: boolean): HTMLElement {
    const { source, path } = row.folder
    const name = path[path.length - 1]
    const key = keyOf(row)
    const element = button(
      'entry folder',
      [
        el('span', 'entry-icon', folderPicture(this.layout === 'icons') ?? icon('folder')),
        el('span', 'entry-title', name),
        el('span', 'entry-place', el('span', 'ellipsis', placeOf(this.nameOf(source), this.at))),
        el('span', 'entry-meta', this.countOf(inside)),
      ],
      (event) => this.clicked(key, () => this.enter(name), event),
    )
    element.dataset.folder = name
    element.classList.toggle('offline', isOffline(source))
    element.classList.toggle('selected', key === this.selected)
    this.tickable(element, key, isOffline(source) || !canTick)
    return el('li', '', element)
  }

  /** Opens a folder of the one that is open. */
  private enter(name: string): void {
    this.at = [...this.at, name]
    this.render()
    this.element.scrollTop = 0
  }

  /** Gives a row its tick while rows are being ticked; one `away` can't have it. */
  private tickable(row: HTMLButtonElement, key: string, away: boolean): void {
    row.dataset.tick = key
    if (!this.selecting) return
    row.prepend(el('span', 'tick', icon('check')))
    row.setAttribute('aria-pressed', String(this.ticked.has(key)))
    // Nothing can be done with it until its folder is back.
    row.disabled = away
  }

  private fileRow(item: Item): HTMLElement {
    const { entry, source, title, ext, codec, place, copies } = item
    const kind = kindOf(source)
    const asList = this.layout === 'list'
    const size = formatSize(entry.size)
    const alsoIn = copies.length ? ` · also in ${[...new Set(copies.map((copy) => copy.root))].join(', ')}` : ''

    const picture = el('span', 'entry-icon', icon(ICONS[entry.kind]))
    if (!asList && ext) picture.append(el('span', 'tag tag-ext', ext))
    if (!asList && codec) picture.append(el('span', 'tag tag-codec', codec))
    const meta = asList ? [ext, codec, size, formatDate(entry.mtime)].filter(Boolean).join(' · ') : size + alsoIn
    const row = button(
      'entry',
      [
        picture,
        el('span', 'entry-title', title),
        el(
          'span',
          'entry-place',
          icon(kind.icon, kind.label),
          el('span', 'ellipsis', asList ? place + alsoIn : place),
        ),
        el('span', 'entry-meta', meta),
      ],
      (event) => this.clicked(entry.key, () => this.options.onSelect(item), event),
    )
    row.dataset.key = entry.key
    row.title = entry.name
    row.classList.toggle('offline', isOffline(source))
    row.classList.toggle('selected', entry.key === this.selected)
    this.tickable(row, entry.key, isOffline(source))
    return el('li', '', row)
  }
}
