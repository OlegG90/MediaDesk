import { button, el, factList, redraw, whenReleased } from '../shared/dom'
import { openFlyout, type FlyoutEntry } from '../shared/flyout'
import { formatDate, formatSize } from '../shared/format'
import { icon } from '../shared/icons'
import type { Entry } from '../shared/types'
import { toolMenu, type ToolRunners } from './file-menu'
import { isOffline, isPlayable, kindOf, type Item } from './library'
import type { TagsView } from './tags'

/** What is read from a file for its details. */
export interface Details {
  /** Goes under the name, before the size. */
  summary?: string
  /** A sound file's tags, above the groups. */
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

interface DetailsOptions {
  tools: ToolRunners
  open: (entry: Entry) => void
  load: (entry: Entry) => Promise<Details>
  onClose: () => void
}

/** The pane beside the list with one file's details and every place it is in. */
export class DetailsPane {
  readonly element = el('aside', 'details')
  private readonly options: DetailsOptions
  private item: Item | null = null
  /** What was read from the file; null while it is being read, or can't be. */
  private details: Details | null = null
  private error = ''
  private tools: FlyoutEntry[] = []
  /** The file as it is now, kept until the tags being edited are done with. */
  private later: Item | null = null
  /** The file whose tags are to be edited once it was read. */
  private toEdit: string | null = null
  /** Stays the same: its menu gives the focus back to it. */
  private readonly toolsButton = button('tools', ['Tools', icon('down')], () => openFlyout(this.toolsButton, this.tools))

  constructor(options: DetailsOptions) {
    this.options = options
    this.toolsButton.setAttribute('aria-haspopup', 'menu')
    this.element.hidden = true
    this.element.setAttribute('aria-label', 'Details')
    this.element.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') this.hide()
    })
  }

  /** The key of the file shown. */
  get key(): string | undefined {
    return this.item?.entry.key
  }

  async show(item: Item): Promise<void> {
    const again = this.key === item.entry.key
    if (again && this.editing) {
      this.later = item
      return
    }
    this.item = item
    this.later = null
    // What is known of the file stays until it is read again.
    if (!again || isOffline(item.source)) this.details = null
    if (!again) {
      this.tools = []
      this.toEdit = null
    }
    this.error = ''
    this.render()
    void this.loadTools(item)
    // An offline folder would only keep the reader waiting.
    if (isOffline(item.source) || !isPlayable(item)) return
    let details: Details | null = null
    let error = ''
    try {
      details = await this.options.load(item.entry)
    } catch (e) {
      error = String(e)
    }
    await whenReleased()
    // Closed, or opened for another file, in the meantime.
    if (this.item?.entry !== item.entry) return
    if (this.editing) {
      this.later = item
      return
    }
    this.details = details
    this.error = error
    if (details?.tags) details.tags.onClosed = () => this.later && void this.show(this.later)
    this.render()
    if (this.toEdit) details?.tags?.edit()
    this.toEdit = null
  }

  private get editing(): boolean {
    return !!this.details?.tags?.editing
  }

  /** Opens the tags for editing, now or once the file was read. */
  editTags({ key }: Entry): void {
    if (this.key !== key) return
    if (this.details?.tags) this.details.tags.edit()
    else if (!this.error) this.toEdit = key
  }

  private async loadTools(item: Item): Promise<void> {
    const tools = await toolMenu(item, this.options.tools)
    await whenReleased()
    if (this.item?.entry !== item.entry || !tools.length) return
    this.tools = tools
    this.render()
  }

  /** Follows the file after the library changed. */
  update(items: Item[]): void {
    const before = this.item
    if (!before) return
    const now = items.find(({ entry }) => entry.key === before.entry.key)
    if (!now) {
      this.hide()
      return
    }
    const same =
      now.entry.size === before.entry.size &&
      now.entry.mtime === before.entry.mtime &&
      isOffline(now.source) === isOffline(before.source)
    if (!same) {
      void this.show(now)
      if (!this.editing) return
    }
    // The entry stays the same object: a read in progress is still about it.
    this.item = { ...now, entry: before.entry }
    if (looks(now) !== looks(before)) this.render()
  }

  hide(): void {
    if (!this.item) return
    this.item = null
    this.element.hidden = true
    this.options.onClose()
  }

  private render(): void {
    const { item, details, error } = this
    if (!item) return
    const { entry, source } = item
    const away = isOffline(source)

    const close = button('quiet icon-only', [icon('close')], () => this.hide())
    close.setAttribute('aria-label', 'Close details')
    const open = button('primary', [away ? `${item.root} is offline` : 'Open'], () => this.options.open(entry))
    open.disabled = away

    const summary = [details?.summary, formatSize(entry.size), item.ext].filter(Boolean).join(' · ')
    const codec: [string, string][] = !details && item.codec ? [['Codec', item.codec]] : []
    const file: [string, string][] = [...codec, ...(details?.file ?? []), ['Modified', formatDate(entry.mtime)]]

    const places = [item, ...item.copies].map((copy, i) => {
      const kind = kindOf(copy.source)
      const where = isOffline(copy.source) ? `${kind.label}, offline` : kind.label
      const note = el('div', 'note muted', `${where} · ${i ? 'same name and size' : 'this file'}`)
      return el('li', '', icon(kind.icon), el('div', '', copy.place, note))
    })

    const content = [
      el('div', 'details-head', el('div', 'grow', el('h2', '', entry.name), el('p', 'muted', summary)), close),
      el('div', 'details-run', open, ...(this.tools.length ? [this.toolsButton] : [])),
      ...(error ? [el('p', 'error', error)] : []),
      ...(details?.tags ? [details.tags.element] : []),
      ...(details?.groups.map(group) ?? []),
      group({ title: 'File', rows: file }),
      el('section', '', el('h3', '', 'Where it is'), el('ul', 'places', ...places)),
    ]
    redraw(this.element, content, (element) => element.className)
    this.element.hidden = false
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
