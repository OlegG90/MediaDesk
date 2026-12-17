import { button, el, redraw } from './dom'
import { formatDate, formatSize } from './format'
import { icon } from './icons'
import { isOffline, isPlayable, kindOf, type Item } from './library'
import type { Entry } from './types'

/** What a section reads from a file for its details. */
export interface Details {
  rows: [string, string][]
  /** Longer text below the rows. */
  text?: string
}

/** What of an item the pane shows, besides the file's own size and time. */
const looks = (item: Item): string =>
  JSON.stringify([item.codec, ...[item, ...item.copies].map(({ place, source }) => [place, kindOf(source), isOffline(source)])])

interface DetailsOptions {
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

  constructor(options: DetailsOptions) {
    this.options = options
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
    this.item = item
    this.details = null
    this.error = ''
    this.render()
    // An offline folder would only keep the reader waiting.
    if (isOffline(item.source) || !isPlayable(item)) return
    let details: Details | null = null
    let error = ''
    try {
      details = await this.options.load(item.entry)
    } catch (e) {
      error = String(e)
    }
    // Closed, or opened for another file, in the meantime.
    if (this.item?.entry !== item.entry) return
    this.details = details
    this.error = error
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
      return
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

    const rows: [string, string][] = [['Format', item.ext || 'None']]
    if (details) rows.push(...details.rows)
    else if (item.codec) rows.push(['Codec', item.codec])
    rows.push(['Size', formatSize(entry.size)], ['Modified', formatDate(entry.mtime)])

    const places = [item, ...item.copies].map((copy, i) => {
      const kind = kindOf(copy.source)
      const where = isOffline(copy.source) ? `${kind.label}, offline` : kind.label
      const note = el('div', 'note muted', `${where} · ${i ? 'same name and size' : 'this file'}`)
      return el('li', '', icon(kind.icon), el('div', '', copy.place, note))
    })

    const content = [
      el('div', 'details-head', el('h2', 'grow', entry.name), close),
      open,
      ...(error ? [el('p', 'error', error)] : []),
      el('dl', 'facts', ...rows.flatMap(([label, value]) => [el('dt', '', label), el('dd', '', value)])),
      ...(details?.text ? [el('p', 'details-text', details.text)] : []),
      el('h3', '', 'Where it is'),
      el('ul', 'places', ...places),
    ]
    redraw(this.element, content, (element) => element.className)
    this.element.hidden = false
  }
}
