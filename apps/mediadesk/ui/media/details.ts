import { button, el, factList, redraw, whenReleased } from '../shared/dom'
import { openFlyout, type FlyoutEntry } from '../shared/flyout'
import { formatDate, formatSize } from '../shared/format'
import { icon } from '../shared/icons'
import type { Entry } from '../shared/types'
import { toolMenu, type ToolRunners } from './file-menu'
import { isOffline, isReadable, kindOf, type Item } from './library'
import type { TagsView } from './tags'

/** What is read from a file for its details. */
export interface Details {
  /** Goes under the name, before the size. */
  summary?: string
  /** The tags of a sound file or a book, above the groups. */
  tags?: TagsView
  groups: Group[]
  /** More about the file as a whole. */
  file?: [string, string][]
}

/** Facts under one title, a line for each track, or a text. */
export type Group = { title: string } & ({ rows: [string, string][] } | { tracks: Track[] } | { text: string })

export interface Track {
  name: string
  kind: string
  /** Short words in frames after the name, e.g. `Forced`. */
  marks: string[]
  /** A smaller line below. */
  more: string
  size?: string
}

/** What of an item the pane shows, besides the file's own size and time. */
const looks = (item: Item): string =>
  JSON.stringify([item.codec, ...[item, ...item.copies].map(({ place, source }) => [place, kindOf(source), isOffline(source)])])

/** How long the file shown before stays in sight while the next one is read, in ms. */
const PATIENCE = 200

interface DetailsOptions {
  tools: ToolRunners
  open: (entry: Entry) => void
  load: (entry: Entry) => Promise<Details>
  /** The file is no longer shown. */
  onClear: () => void
}

/** The right panel's view of one file: its details and every place it is in. */
export class DetailsPane {
  readonly element = el('section', 'details')
  private readonly options: DetailsOptions
  private item: Item | null = null
  /** What was read from the file; null while it is being read, or can't be. */
  private details: Details | null = null
  /** The file shown before, while the next one of its kind is read: its groups keep their place, without the values. */
  private before: Details | null = null
  /** Set while the pane still shows the file before. */
  private held: number | undefined
  private error = ''
  private tools: FlyoutEntry[] = []
  /** The tools of the file in sight, which may still be the one before. */
  private menu: FlyoutEntry[] = []
  /** What is shown once the tags being edited are done with: a file, or none; undefined while nothing waits. */
  private later: Item | null | undefined
  /** The file whose tags are to be edited once it was read. */
  private toEdit: string | null = null
  /** Stays the same: its menu gives the focus back to it. */
  private readonly toolsButton = button('tools', ['Tools', icon('down')], () => openFlyout(this.toolsButton, this.menu))

  constructor(options: DetailsOptions) {
    this.options = options
    this.toolsButton.setAttribute('aria-haspopup', 'menu')
    this.render()
  }

  /** The key of the file shown. */
  get key(): string | undefined {
    return this.item?.entry.key
  }

  async show(item: Item): Promise<void> {
    const again = this.key === item.entry.key
    if (again ? this.editing : this.unsaved) return this.wait(item)
    const isRead = !isOffline(item.source) && isReadable(item)
    const alike = !this.editing && this.item?.entry.kind === item.entry.kind
    if (!isRead) this.before = null
    else if (!again) this.before = alike ? (this.details ?? this.before) : null
    this.item = item
    this.later = undefined
    // What is known of the file stays until it is read again.
    if (!again || isOffline(item.source)) this.details = null
    if (!again) {
      this.tools = []
      this.toEdit = null
    }
    this.error = ''
    // A file read at once takes the place of the one before in one go.
    if (isRead && (!again || this.held !== undefined)) this.hold()
    else this.render()
    const tools = this.loadTools(item)
    // An offline folder would only keep the reader waiting.
    if (!isRead) return
    let details: Details | null = null
    let error = ''
    try {
      details = await this.options.load(item.entry)
    } catch (e) {
      error = String(e)
    }
    await tools
    await whenReleased()
    // Cleared, or shown for another file, in the meantime.
    if (this.item?.entry !== item.entry) return
    if (this.editing) {
      if (this.later === undefined) this.wait(item)
      return
    }
    this.details = details
    this.before = null
    this.error = error
    if (details?.tags) details.tags.onClosed = () => this.goOn()
    this.render()
    if (this.toEdit) details?.tags?.edit()
    this.toEdit = null
  }

  /** Leaves the file before in sight for a moment; going on to yet another file doesn't make it longer. */
  private hold(): void {
    this.held ??= window.setTimeout(async () => {
      await whenReleased()
      if (this.held !== undefined) this.render()
    }, PATIENCE)
  }

  private get editing(): boolean {
    return !!this.details?.tags?.editing
  }

  private get unsaved(): boolean {
    return !!this.details?.tags?.unsaved
  }

  /** Leaves the tags being edited where they are; the file, or none, is shown after them. */
  private wait(item: Item | null): void {
    this.later = item
    this.toEdit = null
    this.details?.tags?.remind(item?.entry.key !== this.key)
  }

  /** The tags are done with: shows what waited for that. */
  private goOn(): void {
    const { later, toEdit } = this
    if (later === null) return this.drop()
    if (!later) return
    void this.show(later)
    this.toEdit = toEdit
  }

  /** Opens the tags for editing, now or once the file was read. */
  editTags({ key }: Entry): void {
    if (this.key !== key) {
      if (this.later?.entry.key === key) this.toEdit = key
      return
    }
    if (this.details?.tags) this.details.tags.edit()
    else if (!this.error) this.toEdit = key
  }

  private async loadTools(item: Item): Promise<void> {
    const tools = await toolMenu(item, this.options.tools)
    await whenReleased()
    if (this.item?.entry !== item.entry || !tools.length) return
    this.tools = tools
    if (this.held === undefined) this.render()
  }

  /** Follows the file after the library changed. */
  update(items: Item[]): void {
    const before = this.item
    if (!before) return
    const now = items.find(({ entry }) => entry.key === before.entry.key)
    const { later } = this
    if (later) this.later = items.find(({ entry }) => entry.key === later.entry.key) ?? null
    if (!now) {
      // Its tags can't be saved any more.
      this.details = null
      if (this.later) void this.show(this.later)
      else this.drop()
      return
    }
    const same =
      now.entry.size === before.entry.size &&
      now.entry.mtime === before.entry.mtime &&
      isOffline(now.source) === isOffline(before.source)
    // What waits was brought up to date above.
    if (!same && this.later === undefined) {
      void this.show(now)
      if (!this.editing) return
    }
    // The entry stays the same object: a read in progress is still about it.
    this.item = { ...now, entry: before.entry }
    if (looks(now) !== looks(before)) this.render()
  }

  /** Shows no file, once the tags being edited are done with. */
  clear(): void {
    if (this.unsaved) this.wait(null)
    else this.drop()
  }

  private drop(): void {
    if (!this.item) return
    this.item = this.details = this.before = null
    this.later = undefined
    this.render()
    this.options.onClear()
  }

  private render(): void {
    clearTimeout(this.held)
    this.held = undefined
    this.menu = this.tools
    const { item, details, before, error } = this
    if (!item) {
      this.element.replaceChildren(el('p', 'muted', 'Choose a file in Media to see its details.'))
      return
    }
    const { entry, source } = item
    const away = isOffline(source)

    const open = button('primary', [away ? `${item.root} is offline` : 'Open'], () => this.options.open(entry))
    open.disabled = away

    const read = details ?? before
    const summary = [details?.summary ?? (before?.summary && '…'), formatSize(entry.size), item.ext].filter(Boolean).join(' · ')
    const codec: [string, string][] = !read && item.codec ? [['Codec', item.codec]] : []
    const unread = before?.file?.map(([label]): [string, string] => [label, '']) ?? []
    const file: [string, string][] = [...codec, ...(details?.file ?? unread), ['Modified', formatDate(entry.mtime)]]

    const places = [item, ...item.copies].map((copy, i) => {
      const kind = kindOf(copy.source)
      const where = isOffline(copy.source) ? `${kind.label}, offline` : kind.label
      const note = el('div', 'note muted', `${where} · ${i ? 'same name and size' : 'this file'}`)
      return el('li', '', icon(kind.icon), el('div', '', copy.place, note))
    })

    const groups = [...(read?.tags ? [read.tags.element] : []), ...(read?.groups.map(group) ?? [])]
    if (before) {
      for (const element of groups) {
        element.classList.add('unread')
        element.inert = true
      }
    }

    const content = [
      el('div', 'details-head', el('h2', '', entry.name), el('p', 'muted', summary)),
      el('div', 'details-run', open, ...(this.tools.length ? [this.toolsButton] : [])),
      ...(error ? [el('p', 'error', error)] : []),
      ...groups,
      group({ title: 'File', rows: file }),
      el('section', '', el('h3', '', 'Where it is'), el('ul', 'places', ...places)),
    ]
    redraw(this.element, content, (element) => element.className)
  }
}

/** One group of the pane; one of tracks says how many there are. */
function group(content: Group): HTMLElement {
  const title = el('h3', '', content.title)
  if ('rows' in content) {
    return el('section', '', title, factList(content.rows))
  }
  if ('text' in content) {
    if (!content.text) title.append(el('span', 'muted', 'none in the file'))
    return el('section', '', title, ...(content.text ? [el('p', 'details-text', content.text)] : []))
  }
  const { tracks } = content
  title.append(el('span', 'muted', tracks.length ? String(tracks.length) : 'none in the file'))
  return el('section', '', title, ...(tracks.length ? [el('ul', 'tracks', ...tracks.map(trackRow))] : []))
}

const trackRow = (track: Track): HTMLElement => el('li', '', ...trackText(track))

/** What a line for a track says. */
export function trackText({ name, kind, marks, more, size }: Track): HTMLElement[] {
  const text = el('div', 'grow', el('b', '', name), ` · ${kind}`, ...marks.map((mark) => el('span', 'mark', mark)))
  if (more) text.append(el('div', 'note muted', more))
  return [text, ...(size ? [el('span', 'note muted', size)] : [])]
}
