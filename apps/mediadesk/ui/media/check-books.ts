import { invoke } from '@tauri-apps/api/core'
import { attempt, button, el } from '../shared/dom'
import { icon } from '../shared/icons'
import { EDIT_BOOK_TAGS, isOn } from '../shared/modules'
import type { Entry } from '../shared/types'
import { bookTags, type BookInfo } from './books'
import { books, compare, isFine, isRepairable, summary, verdict, type Checked, type Finding, type Result } from './findings'
import { TagForm, type TagSheet } from './tags'

/** The fields that a finding may ask for; the details have the others. */
const ASKED = ['title', 'authors', 'language']

/** A book with something to say of it, and its place in the list. */
interface Row {
  result: Result
  element: HTMLElement
  /** It is to be repaired. */
  ticked: boolean
  open: boolean
  form: TagForm | null
  /** It is checked again after its tags were written. */
  again: boolean
}

interface CheckOptions {
  /** Hears that the books are being repaired. */
  onStarted: () => void
  /** Hears what went wrong when the dialog is closed by then. */
  onFailed: (why: string) => void
  /** The tags of a book were written. */
  onSaved: (entry: Entry) => void
}

/** The dialog that says what is wrong with books, and offers what can be done about it. */
export class CheckBooksDialog {
  readonly element = el('section', 'dialog check-dialog')
  private readonly options: CheckOptions
  private readonly what = el('p', 'what')
  private readonly summary = el('p', 'about muted')
  private readonly list = el('ul', 'checked')
  private readonly hint = el('p', 'hint muted', 'Repaired books are new files beside the originals, which stay.')
  private readonly error = el('p', 'error')
  private readonly repair = button('primary', [], () => void this.start())
  private readonly close = button('cancel', [], () => (this.checking ? this.stop() : this.leave()))
  private rows: Row[] = []
  /** What was found of every book so far, by its key. */
  private results = new Map<string, Result>()
  private total = 0
  private checking = false
  private stopped = false
  private starting = false
  /** The tags of a book were written from here. */
  private edited = false
  /** Counts the openings: what was read for an earlier one is dropped. */
  private turn = 0

  constructor(options: CheckOptions) {
    this.options = options
    this.element.hidden = true
    this.element.setAttribute('role', 'dialog')
    this.element.setAttribute('aria-label', 'Check books')
    this.summary.setAttribute('role', 'status')
    this.element.append(
      el('h2', '', 'Check books'), this.what, this.summary, this.list, this.hint, this.error,
      el('p', 'dialog-buttons', this.repair, this.close),
    )
    this.element.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') this.leave()
    })
  }

  /** Opens it and checks the books; `what` says which they are. */
  show(what: string, entries: Entry[], isFolder: boolean): void {
    if (this.starting) return
    // Tags that were typed for another book bring it back as it was.
    if (this.remindOfTyped()) {
      this.element.hidden = false
      return this.close.focus()
    }
    this.what.textContent = isFolder ? `${books(entries.length)} in ${what}` : what
    this.rows = []
    this.results.clear()
    this.list.replaceChildren()
    this.total = entries.length
    this.stopped = this.edited = false
    this.error.hidden = true
    this.element.hidden = false
    void this.check(entries)
    this.close.focus()
  }

  /** Closes it, but not with tags that were typed and not saved. */
  private leave(): void {
    if (!this.remindOfTyped()) this.hide()
  }

  /** Shows the tags that were typed and not saved, if there are any. */
  private remindOfTyped(): boolean {
    const typed = this.rows.find(({ form }) => form?.isChanged)
    typed?.form?.remind(true)
    return !!typed
  }

  hide(): void {
    if (this.starting) return
    if (this.checking) this.stop()
    this.turn++
    this.element.hidden = true
  }

  private stop(): void {
    this.turn++
    this.checking = false
    this.stopped = true
    this.render()
  }

  private async check(entries: Entry[]): Promise<void> {
    const turn = ++this.turn
    this.checking = true
    this.render()
    for (const entry of entries) {
      const result = await read(entry)
      if (turn !== this.turn) return
      this.take(result)
      this.render()
    }
    this.checking = false
    // A single book has nothing else to look at.
    if (this.total === 1 && this.rows.length && !this.rows[0].open) this.unfold(this.rows[0], true)
    this.render()
  }

  /** Puts a book in its place in the list, unless it is fine. */
  private take(result: Result): void {
    this.results.set(result.entry.key, result)
    if (isFine(result)) return
    const row: Row = { result, element: el('li'), ticked: isRepairable(result), open: false, form: null, again: false }
    const next = this.rows.findIndex((other) => compare(result, other.result) < 0)
    if (next < 0) this.list.append(row.element)
    else this.rows[next].element.before(row.element)
    this.rows.splice(next < 0 ? this.rows.length : next, 0, row)
    this.draw(row)
  }

  /** Checks a book again after its tags were written; it stays where it is, unless it is fine now. */
  private async again(row: Row): Promise<void> {
    const { entry } = row.result
    const turn = this.turn
    row.again = true
    this.draw(row)
    const result = await read(entry)
    row.again = false
    // Another check has been opened since.
    if (this.rows.indexOf(row) < 0) return
    this.results.set(entry.key, result)
    row.ticked = isRepairable(result) && (row.ticked || !isRepairable(row.result))
    row.result = result
    if (isFine(result)) {
      this.rows.splice(this.rows.indexOf(row), 1)
      row.element.remove()
    } else {
      this.draw(row)
    }
    this.render()
    if (turn !== this.turn || this.element.hidden) return
    const next = row.element.isConnected ? row.element.querySelector<HTMLElement>('.checked-name') : this.close
    next?.focus()
  }

  private unfold(row: Row, open: boolean): void {
    row.open = open
    this.draw(row)
  }

  /** Draws a book: its tick, its name, and its findings once it is unfolded. */
  private draw(row: Row): void {
    const { result, open } = row
    const { name } = result.entry
    const { text, tone } = verdict(result)
    const tick = el('input')
    tick.type = 'checkbox'
    tick.checked = row.ticked
    tick.setAttribute('aria-label', `Repair ${name}`)
    tick.addEventListener('change', () => {
      row.ticked = tick.checked
      this.render()
    })
    const head = button('quiet checked-name', [icon('book'), el('b', 'grow', name), el('span', tone, text), icon(open ? 'up' : 'down')], () => {
      if (row.form?.isChanged) return row.form.remind(true)
      row.form = null
      this.unfold(row, !row.open)
      row.element.querySelector<HTMLElement>('.checked-name')?.focus()
    })
    head.setAttribute('aria-expanded', String(open))
    const box = el('span', 'checked-tick', ...(isRepairable(result) ? [tick] : []))
    row.element.replaceChildren(el('div', 'checked-head', box, head), ...(open ? [this.findings(row)] : []))
  }

  private findings(row: Row): HTMLElement {
    const { result } = row
    if ('failed' in result) return el('p', 'findings error', result.failed)
    if (result.checked.protected) return el('p', 'findings muted', 'DRM protects this book, so it can’t be checked or repaired.')
    return el('ul', 'findings', ...result.checked.findings.map((finding) => this.finding(row, finding)))
  }

  private finding(row: Row, finding: Finding): HTMLElement {
    const { text, place, weight, remedy } = finding
    const sign = icon(weight === 'error' ? 'warning' : 'info', weight === 'error' ? 'Error' : 'Warning')
    sign.classList.add(weight === 'error' ? 'error' : 'warn')
    const element = el('li')
    const words = el('div', 'grow', text, el('div', 'note muted', place))
    element.append(el('div', 'finding', sign, words, this.remedy(row, element, remedy)))
    return element
  }

  /** What can be done about a finding. */
  private remedy(row: Row, element: HTMLElement, remedy: Finding['remedy']): HTMLElement {
    if (remedy === 'repair') return el('span', 'good', 'Can be repaired')
    if (remedy === 'none') return el('span', 'muted', 'Can’t be repaired')
    if (!isOn(EDIT_BOOK_TAGS)) return el('span', 'muted', 'Edit book tags is off')
    const edit = button('quiet', ['Edit tags'], () => void this.editTags(row, element))
    edit.disabled = row.again
    return edit
  }

  /** Unfolds the fields under the finding that asks for them. */
  private async editTags(row: Row, element: HTMLElement): Promise<void> {
    if (row.form) return row.form.focus(ASKED)
    const { entry } = row.result
    let sheet: TagSheet
    try {
      sheet = bookTags(entry, await invoke<BookInfo>('file_details', { key: entry.key }))
    } catch (why) {
      return this.say(`${entry.name}: ${String(why)}`)
    }
    // Folded, or opened under another finding, in the meantime.
    if (row.form || !element.isConnected) return
    const asked = { ...sheet, fields: sheet.fields.filter(({ key }) => ASKED.includes(key)) }
    row.form = new TagForm(
      asked,
      (saved) => {
        row.form = null
        if (saved) {
          this.edited = true
          this.options.onSaved(entry)
          void this.again(row)
        } else {
          this.draw(row)
          row.element.querySelector<HTMLElement>('.checked-name')?.focus()
        }
      },
      (why) => this.say(`${entry.name}: ${why}`),
    )
    element.append(row.form.element)
    row.form.focus(ASKED)
  }

  private say(why: string): void {
    if (this.element.hidden) return this.options.onFailed(why)
    this.error.textContent = why
    this.error.hidden = false
  }

  private get ticked(): Row[] {
    return this.rows.filter(({ ticked }) => ticked)
  }

  private render(): void {
    const results = [...this.results.values()]
    if (this.checking) this.summary.textContent = this.total > 1 ? `Checking, ${results.length + 1} of ${this.total}…` : 'Checking…'
    else if (this.stopped) this.summary.textContent = `Stopped after ${results.length} of ${this.total}.${results.length ? ` ${summary(results, this.edited)}` : ''}`
    else this.summary.textContent = summary(results, this.edited)
    this.list.hidden = !this.rows.length
    const count = this.ticked.length
    const can = this.rows.some(({ result }) => isRepairable(result))
    this.hint.hidden = this.repair.hidden = !can
    this.repair.textContent = count ? `Repair ${books(count)}` : 'Repair'
    this.repair.disabled = !count || this.checking || this.starting
    this.close.textContent = this.checking ? 'Stop' : 'Close'
  }

  /** Has the ticked books repaired. */
  private async start(): Promise<void> {
    if (this.remindOfTyped()) return
    const files = this.ticked.flatMap(({ result }) =>
      'checked' in result ? [{ key: result.entry.key, size: result.checked.size, mtime: result.checked.mtime }] : [],
    )
    if (!files.length || this.starting) return
    this.starting = true
    this.render()
    await attempt(this.error, () => invoke('repair_books', { files }))
    this.starting = false
    this.render()
    if (!this.error.hidden) return
    this.hide()
    this.options.onStarted()
  }
}

/** What the check says of a book. */
async function read(entry: Entry): Promise<Result> {
  try {
    return { entry, checked: await invoke<Checked>('check_book', { key: entry.key }) }
  } catch (why) {
    return { entry, failed: String(why) }
  }
}

