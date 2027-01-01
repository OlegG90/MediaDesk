import { invoke } from '@tauri-apps/api/core'
import {
  brief, counted, day, done, moment, place, steps, summary,
  type Finding, type Group, type Outcome, type Progress, type Snapshot,
} from './library-report'
import { attempt, button, el, redraw, whenReleased } from './shared/dom'
import { icon, type IconName } from './shared/icons'

/** How often a check that runs is asked how far it is. */
const CHECK = 400
/** How many findings of a group are shown at once. */
const PART = 100

const LOOKS: Record<'error' | 'warning' | 'none', [IconName, string]> = {
  error: ['warning', 'error'],
  warning: ['info', 'warn'],
  none: ['clock', 'muted'],
}

/** The check that runs, or the last one. */
export interface Check {
  /** The id of the catalog. */
  catalog: string
  folder: string
  /** The folder of the catalog, when a copy of it is checked. */
  copyOf: string | null
  running: boolean
  progress: Progress
  error: string | null
}

/** How many minutes the clock here is ahead of UTC. */
const zone = (): number => -new Date().getTimezoneOffset()

/** The page where a Calibre library is checked, and what was found in it. */
export class LibraryCheckPage {
  readonly element = el('section', 'page wide library-check')
  /** The last check, on whatever page the user is. */
  check: Check | null = null
  private outcome: Outcome | null = null
  private since: number | null = null
  private readonly error = el('p', 'error')
  private readonly path = el('p', 'mono muted')
  private readonly buttons = el('div', 'head-buttons')
  /** Said aloud when it changes. */
  private readonly status = el('p')
  private readonly content = el('div')
  private readonly open = new Set<string>()
  /** How many findings of a group are shown, where it isn't the first part. */
  private readonly shown = new Map<string, number>()
  private watching = false
  private readonly options: { back: () => void; changed: () => void }

  /** `back` shows the catalogs again; `changed` hears of a check's progress. */
  constructor(options: { back: () => void; changed: () => void }) {
    this.options = options
    this.element.hidden = this.error.hidden = true
    this.status.setAttribute('role', 'status')
    const crumbs = el('div', 'crumbs', button('quiet', ['Catalogs'], () => options.back()), icon('right'), el('h1', '', 'Check library'))
    this.element.append(el('div', 'page-head', crumbs, this.buttons), this.path, this.error, this.status, this.content)
  }

  /** What came of the last check, in a few words. */
  get brief(): string | undefined {
    return this.outcome ? brief(this.outcome) : undefined
  }

  /** Follows a check that runs already, or has the result of one that is over. */
  async load(): Promise<void> {
    this.check = await invoke<Check | null>('library_check')
    if (!this.check) this.outcome = null
    else if (this.check.running) void this.watch()
    // A snapshot may have been deleted meanwhile.
    else await this.read()
  }

  /** Checks the library of a catalog, or a copy of it in another folder. */
  async start(catalog: string, folder: string, copy: string | null): Promise<void> {
    this.element.hidden = false
    this.path.textContent = copy ?? folder
    this.status.textContent = 'Opening the library…'
    this.content.replaceChildren()
    this.buttons.replaceChildren()
    let started = false
    await attempt(this.error, async () => (started = await invoke<boolean>('check_library', { id: catalog, copy })))
    if (!started) {
      this.status.textContent = ''
      if (this.error.hidden) this.options.back()
      return
    }
    this.outcome = this.since = null
    this.open.clear()
    this.shown.clear()
    await this.watch()
  }

  /** Shows the check that runs, or what came of the last one. */
  async show(): Promise<void> {
    this.element.hidden = false
    this.error.hidden = true
    await this.load()
    this.render()
  }

  private async watch(): Promise<void> {
    if (this.watching) return
    this.watching = true
    try {
      for (;;) {
        this.check = await invoke<Check | null>('library_check')
        if (!this.check?.running) break
        await whenReleased()
        this.render()
        this.options.changed()
        await new Promise((resolve) => setTimeout(resolve, CHECK))
      }
      await this.read()
      this.options.changed()
    } finally {
      this.watching = false
    }
  }

  /** Reads what was found, compared with the chosen snapshot. */
  private async read(): Promise<void> {
    if (this.check && !this.check.error) {
      await attempt(this.error, async () => {
        this.outcome = await invoke<Outcome>('library_report', { since: this.since, zone: zone() })
        this.since = this.outcome.since
      })
    }
    await whenReleased()
    this.render()
  }

  private render(): void {
    const { check, outcome } = this
    if (this.element.hidden || !check) return
    this.path.textContent = check.folder
    const idOf = (element: HTMLElement): string | undefined => element.dataset.id
    const act = (kind: string, label: string, run: () => void): HTMLButtonElement => {
      const control = button(kind, [label], run)
      control.dataset.id = label
      return control
    }
    if (check.running) {
      redraw(this.buttons, [act('', 'Stop', () => void invoke('stop_library_check').catch(console.error))], idOf)
      this.say('Checking. Nothing is changed in the library, and you can go on with other work in Media Desk.')
      this.content.replaceChildren(...this.progress(check.progress))
      return
    }
    const again = act('', 'Check again', () => void this.start(check.catalog, check.folder, check.copyOf && check.folder))
    if (check.error || !outcome) {
      redraw(this.buttons, [again], idOf)
      this.say('')
      this.content.replaceChildren(el('p', 'error', check.error ?? ''))
      return
    }
    const keep = outcome.canKeep ? [act('primary', 'Save snapshot', () => void this.keep())] : []
    redraw(this.buttons, [again, act('', 'Save list…', () => void this.save()), ...keep], idOf)
    this.say(summary(outcome.report))
    redraw(this.content, [...this.notices(check, outcome), this.groups(outcome.report.groups), ...this.comparison(check, outcome)], idOf)
  }

  private say(text: string): void {
    if (this.status.textContent !== text) this.status.textContent = text
  }

  private progress(progress: Progress): HTMLElement[] {
    const bar = el('progress')
    bar.setAttribute('aria-label', 'Progress')
    bar.value = done(progress)
    const looks = { done: ['check', 'good'], now: ['clock', 'accent'], later: undefined } as const
    const rows = steps(progress).map(({ label, note, state }) => {
      const look = looks[state]
      const sign = el('span', `sign ${look?.[1] ?? ''}`, ...(look ? [icon(look[0], state === 'done' ? 'Done' : 'Now')] : []))
      return el('li', state, sign, el('span', 'grow', label), el('span', 'note muted', note))
    })
    return [bar, el('ol', 'check-steps', ...rows)]
  }

  /** What is to be known before the findings are read. */
  private notices({ copyOf }: Check, { report, isAnother, kept }: Outcome): HTMLElement[] {
    const plain: (Node | string)[][] = []
    const notices: (Node | string)[][] = []
    if (kept !== null) plain.push(['The snapshot is saved. The next checks are compared with it.'])
    if (copyOf) {
      const end = isAnother
        ? '. It is another library, or its own id can’t be read, so it isn’t compared with the snapshots.'
        : '. It isn’t added to Catalogs and is compared with the snapshots of that library.'
      plain.push([isAnother ? 'This was checked as a copy of ' : 'This is a copy of the library in ', el('span', 'mono', copyOf), end])
    }
    if (report.stopped) notices.push(['The check was stopped, so this isn’t all.'])
    if (report.brokenOff) notices.push([`${report.brokenOff}. What was found by then is below; it isn’t all.`])
    if (report.damage !== null) notices.push([`metadata.db isn’t whole: ${report.damage}. Below is what could be read of it, so books may be missing from the list and their files look unknown.`])
    if (report.changed) notices.push(['metadata.db changed while the library was checked. Check again for the library as it is now.'])
    const show = (kind: string) => (content: (Node | string)[]) => el('p', kind, el('span', '', ...content))
    return [...plain.map(show('notice plain')), ...notices.map(show('notice'))]
  }

  /** What has changed since a snapshot, with the choice of it. */
  private comparison({ copyOf }: Check, outcome: Outcome): HTMLElement[] {
    const { report, snapshots, since, changes, isAnother, canKeep } = outcome
    if (isAnother) return []
    if (report.stopped || report.brokenOff) {
      return [el('p', 'muted comparison', 'It isn’t compared with the snapshots: that takes a check that ran to its end.')]
    }
    if (since === null) {
      const text = canKeep ? 'Save a snapshot when the library is as it should be: the next check says what has changed since.' : ''
      return text && !copyOf ? [el('p', 'muted comparison', text)] : []
    }
    const select = el('select')
    select.dataset.id = 'since'
    select.setAttribute('aria-label', 'Snapshot to compare with')
    select.append(...[...snapshots].reverse().map(({ taken }) => new Option(named(taken, snapshots), String(taken), false, taken === since)))
    select.addEventListener('change', () => {
      this.since = Number(select.value)
      void this.read()
    })
    const head = el('div', 'since comparison', el('h2', '', 'Since the snapshot of'), select)
    return [head, changes.length ? this.groups(changes) : el('p', 'muted', 'Nothing has changed.')]
  }

  private groups(groups: Group[]): HTMLElement {
    return el('div', 'finding-groups', ...groups.map((group) => this.group(group)))
  }

  private group({ kind, label, what, weight, findings }: Group): HTMLElement {
    const isOpen = this.open.has(kind)
    const [sign, tone] = LOOKS[weight ?? 'none']
    const mark = el('span', `sign ${tone}`, icon(sign, weight === null ? undefined : weight === 'error' ? 'Error' : 'Warning'))
    const head = button(
      'quiet finding-head',
      [mark, el('b', '', label), el('span', 'grow note muted', what), el('span', '', findings.length.toLocaleString('en')), icon(isOpen ? 'up' : 'down')],
      () => {
        if (!this.open.delete(kind)) this.open.add(kind)
        this.render()
      },
    )
    head.dataset.id = `group ${kind}`
    head.setAttribute('aria-expanded', String(isOpen))
    const group = el('section', '', head)
    if (!isOpen) return group
    const count = this.shown.get(kind) ?? PART
    group.append(el('ul', '', ...findings.slice(0, count).map((finding) => this.finding(kind, finding))))
    if (findings.length > count) {
      const more = button('quiet more', [`Show ${Math.min(PART, findings.length - count)} more of ${findings.length.toLocaleString('en')}`], () => {
        this.shown.set(kind, count + PART)
        this.render()
      })
      more.dataset.id = `more ${kind}`
      group.append(more)
    }
    return group
  }

  private finding(kind: string, { name, path, text }: Finding): HTMLElement {
    const show = button('quiet', ['Show'], () => void attempt(this.error, () => invoke('show_in_library', { path })))
    show.dataset.id = `show ${kind} ${path}`
    show.setAttribute('aria-label', `Show ${name} in Explorer`)
    const where = el('div', 'note muted path', place(path))
    where.title = path
    return el('li', '', el('div', 'what', el('div', '', name), where), el('span', 'muted', text), show)
  }

  private async keep(): Promise<void> {
    await attempt(this.error, () => invoke('save_snapshot'))
    await this.read()
    this.options.changed()
  }

  private async save(): Promise<void> {
    await attempt(this.error, () => invoke('save_findings', { since: this.since, zone: zone() }))
  }
}

/** A snapshot by its day, with the time where the day has more of them. */
const named = (taken: number, all: Snapshot[]): string => (all.filter((one) => day(one.taken) === day(taken)).length > 1 ? moment(taken) : day(taken))

/** The dialog with the snapshots of a library, where they are deleted. */
export class SnapshotsDialog {
  readonly element = el('section', 'dialog snapshots')
  private readonly list = el('ul')
  private readonly error = el('p', 'error')
  private readonly close = button('', ['Close'], () => this.hide())
  private readonly changed: () => void
  private id = ''
  /** The one that waits for the user to say it again. */
  private asked: number | null = null

  constructor(changed: () => void) {
    this.changed = changed
    this.element.hidden = this.error.hidden = true
    this.element.setAttribute('role', 'dialog')
    this.element.setAttribute('aria-label', 'Snapshots')
    const note = 'What the library was when each was saved. A check compares with the last one, or with another that you choose there.'
    this.element.append(el('h2', '', 'Snapshots'), el('p', 'muted', note), this.list, this.error, el('p', 'dialog-buttons', this.close))
    this.element.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') this.hide()
    })
  }

  async show(id: string): Promise<void> {
    this.id = id
    this.asked = null
    this.error.hidden = true
    await this.read()
    this.element.hidden = false
    this.close.focus()
  }

  hide(): void {
    this.element.hidden = true
  }

  private async read(): Promise<void> {
    await attempt(this.error, async () => this.render(await invoke<Snapshot[]>('snapshots', { id: this.id })))
  }

  private render(all: Snapshot[]): void {
    const rows = [...all].reverse().map((one) => {
      const { taken, books, files } = one
      const isAsked = this.asked === taken
      const remove = button(isAsked ? 'danger' : 'quiet', [isAsked ? 'Delete for good' : 'Delete'], () => {
        if (!isAsked) {
          this.asked = taken
          this.render(all)
          return
        }
        void this.remove(taken)
      })
      remove.dataset.id = String(taken)
      remove.setAttribute('aria-label', `${isAsked ? 'Delete for good' : 'Delete'} the snapshot of ${moment(taken)}`)
      return el('li', '', el('div', 'grow', el('div', '', moment(taken)), el('div', 'note muted', `${counted(books, 'book')}, ${counted(files, 'file')}`)), remove)
    })
    redraw(this.list, rows.length ? rows : [el('li', 'muted', 'No snapshot is kept.')], (element) => element.dataset.id)
  }

  private async remove(taken: number): Promise<void> {
    this.asked = null
    await attempt(this.error, () => invoke('delete_snapshot', { id: this.id, taken }))
    const failed = !this.error.hidden && this.error.textContent
    await this.read()
    if (failed) [this.error.textContent, this.error.hidden] = [failed, false]
    if (!this.element.contains(document.activeElement)) this.close.focus()
    this.changed()
  }
}
