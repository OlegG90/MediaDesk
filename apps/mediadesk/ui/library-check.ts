import { invoke } from '@tauri-apps/api/core'
import {
  brief, day, done, moment, place, remains, size, steps, summary,
  type Finding, type Fix, type Group, type Outcome, type Part, type Progress, type Snapshot,
} from './library-report'
import { label as fixLabel, outcome as fixOutcome } from './library-fix'
import { change, FixDialog } from './library-fix-dialog'
import { attempt, button, el, redraw, whenReleased } from './shared/dom'
import { count } from './shared/format'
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
  /** What runs is this fix, and no check. */
  fixing: Fix | null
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
  /** What is ignored, to take it back. */
  private readonly ignored = el('div')
  private readonly dialog = new FixDialog()
  /** What the user ticked or unticked, by the finding and its fix. */
  private readonly ticks = new Map<string, boolean>()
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
    const crumbs = el('div', 'crumbs', button('crumb', ['Catalogs'], () => options.back()), icon('right'), el('h1', '', 'Check library'))
    this.element.append(el('div', 'page-head', crumbs, this.buttons), this.path, this.error, el('div', 'check-summary', this.status, this.ignored), this.content, this.dialog.element)
  }

  /** What came of the last check, in a few words. */
  get brief(): string | undefined {
    return this.outcome ? brief(this.outcome) : undefined
  }

  /** Follows a check that runs already, or has the result of one that is over. */
  async load(): Promise<void> {
    this.check = await invoke<Check | null>('library_check')
    if (this.check?.running) void this.watch()
    // A snapshot may have been deleted meanwhile, or the catalog removed.
    else await this.read()
  }

  /** Checks the library of a catalog, or a copy of it in another folder. */
  async start(catalog: string, folder: string, copy: string | null): Promise<void> {
    this.element.hidden = false
    this.path.textContent = copy ?? folder
    this.status.textContent = 'Opening the library…'
    this.content.replaceChildren()
    this.buttons.replaceChildren()
    this.ignored.replaceChildren()
    let started = false
    await attempt(this.error, async () => (started = await invoke<boolean>('check_library', { id: catalog, copy, zone: zone() })))
    if (!started) {
      this.status.textContent = ''
      if (this.error.hidden) this.options.back()
      return
    }
    this.outcome = this.since = null
    this.open.clear()
    this.shown.clear()
    this.ticks.clear()
    await this.watch()
  }

  /** Shows the check that runs, or what came of the last one. */
  async show(): Promise<void> {
    this.element.hidden = false
    this.error.hidden = true
    await this.load()
    this.render()
  }

  /** Closes what is open when another page is shown. */
  leave(): void {
    this.dialog.hide()
  }

  /** Follows what runs, also while `until` says that it is only about to. */
  private async watch(until: () => boolean = () => true): Promise<void> {
    if (this.watching) return
    this.watching = true
    try {
      for (;;) {
        this.check = await invoke<Check | null>('library_check')
        if (!this.check?.running && until()) break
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
    if (!this.check) this.outcome = this.since = null
    else if (!this.check.error) {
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
    if (!check.running && outcome) this.showIgnored(outcome)
    else this.ignored.replaceChildren()
    if (check.running && check.fixing) {
      const { read, files, reading } = check.progress
      redraw(this.buttons, [act('', 'Stop', () => void invoke('stop_library_check').catch(console.error))], idOf)
      this.say('The files that you ticked are being changed. Stop leaves the rest as they are.')
      const bar = el('progress')
      bar.setAttribute('aria-label', 'Progress')
      bar.value = done(check.progress, true)
      this.content.replaceChildren(bar, el('p', 'note muted', files ? `${read.toLocaleString('en')} of ${files.toLocaleString('en')} · ${place(reading)}` : ''))
      return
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
    this.say(outcome.fixed ? remains(outcome) : summary(outcome.report))
    redraw(this.content, [...this.notices(check, outcome), this.groups(outcome.report.groups, outcome), ...this.comparison(check, outcome)], idOf)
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
  private notices({ copyOf }: Check, { report, isAnother, kept, fixed, hasBin }: Outcome): HTMLElement[] {
    const notices: HTMLElement[] = []
    const tell = (kind: string, ...content: (Node | string)[]) => notices.push(el('p', kind, el('span', '', ...content)))
    if (fixed) {
      const more = (fixed.left.length > 10 ? [`and ${fixed.left.length - 10} more`] : []).map((text) => el('li', '', text))
      const left = fixed.left.slice(0, 10).map(({ name, why }) => el('li', '', `${name}: ${why}`))
      notices.push(el('div', 'notice plain', el('div', '', fixOutcome(fixed, hasBin), ...(left.length ? [el('ul', '', ...left, ...more)] : []))))
    }
    if (kept !== null) tell('notice plain', 'The snapshot is saved. The next checks are compared with it.')
    if (copyOf) {
      const end = isAnother
        ? '. It is another library, or its own id can’t be read, so it isn’t compared with the snapshots.'
        : '. It isn’t added to Catalogs and is compared with the snapshots of that library.'
      tell('notice plain', isAnother ? 'This was checked as a copy of ' : 'This is a copy of the library in ', el('span', 'mono', copyOf), end)
    }
    if (report.stopped) tell('notice', 'The check was stopped, so this isn’t all.')
    if (report.brokenOff) tell('notice', `${report.brokenOff}. What was found by then is below; it isn’t all.`)
    if (report.damage !== null) tell('notice', `metadata.db isn’t whole: ${report.damage}. Below is what could be read of it, so books may be missing from the list and their files look unknown.`)
    if (report.changed) tell('notice', 'metadata.db changed while the library was checked. Check again for the library as it is now.')
    return notices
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

  /** How many findings are ignored; they unfold below, to take that back. */
  private showIgnored({ ignored, canIgnore }: Outcome): void {
    const many = ignored.reduce((all, group) => all + size(group), 0)
    const isOpen = this.open.has('ignored')
    const toggle = button('quiet', [`${many.toLocaleString('en')} ignored`, icon(isOpen ? 'up' : 'down')], () => {
      if (!this.open.delete('ignored')) this.open.add('ignored')
      this.render()
    })
    toggle.dataset.id = 'ignored'
    toggle.setAttribute('aria-expanded', String(isOpen))
    const rows = ignored.flatMap(({ kind, label, parts }) =>
      parts.flatMap(({ findings }) =>
        findings.map((finding) => {
          const back = button('quiet', ['Take back'], () => void this.ignore(kind, finding, false))
          back.dataset.id = `back ${kind} ${finding.path} ${finding.text}`
          back.setAttribute('aria-label', `Tell of ${finding.name} again`)
          const where = el('div', 'note muted path', `${label} · ${place(finding.path)}`)
          return el('li', '', el('span'), el('div', 'what', el('div', '', finding.name), where), el('span', 'muted', finding.text), ...(canIgnore ? [back] : []))
        }),
      ),
    )
    const content = many ? [toggle, ...(isOpen ? [el('ul', 'ignored', ...rows)] : [])] : []
    redraw(this.ignored, content, (element) => element.dataset.id)
  }

  private async ignore(kind: string, { path, text }: Finding, on: boolean): Promise<void> {
    await attempt(this.error, () => invoke('ignore_finding', { finding: { kind, path, text }, on }))
    await this.keepingError(() => this.read())
    this.options.changed()
  }

  /** Runs what reads the check again, without losing why the change before it failed. */
  private async keepingError(run: () => Promise<void>): Promise<void> {
    const failed = !this.error.hidden && this.error.textContent
    await run()
    if (failed) [this.error.textContent, this.error.hidden] = [failed, false]
  }

  /** The groups; with the outcome of the check, those of now, about which something can be done. */
  private groups(groups: Group[], now?: Outcome): HTMLElement {
    return el('div', 'finding-groups', ...groups.map((group) => this.group(group, now)))
  }

  private group(whole: Group, now?: Outcome): HTMLElement {
    const { kind, label, what, weight, parts } = whole
    const isOpen = this.open.has(kind)
    const [sign, tone] = LOOKS[weight ?? 'none']
    const mark = el('span', `sign ${tone}`, icon(sign, weight === null ? undefined : weight === 'error' ? 'Error' : 'Warning'))
    const head = button(
      'quiet finding-head',
      [mark, el('b', '', label), el('span', 'grow note muted', what), el('span', '', size(whole).toLocaleString('en')), icon(isOpen ? 'up' : 'down')],
      () => {
        if (!this.open.delete(kind)) this.open.add(kind)
        this.render()
      },
    )
    head.dataset.id = `group ${kind}`
    head.setAttribute('aria-expanded', String(isOpen))
    const group = el('section', '', head)
    if (!isOpen) return group
    group.append(...parts.map((part, at) => this.part(kind, `${kind} ${at}`, part, now)))
    return group
  }

  /** Findings with one thing to do about them, for those that are ticked. */
  private part(kind: string, id: string, { what, fix, findings }: Part, now?: Outcome): HTMLElement {
    const can = fix !== null && !!now?.fixes.includes(fix)
    const keyOf = (finding: Finding): string => `${kind} ${fix} ${finding.path}`
    // What can't be had back is ticked only by the user.
    const isOn = (finding: Finding): boolean => this.ticks.get(keyOf(finding)) ?? (finding.ticked && !!now?.hasBin)
    const tick = (name: string, dataId: string, on: boolean, change: (on: boolean) => void): HTMLInputElement => {
      const box = el('input')
      box.type = 'checkbox'
      box.checked = on
      box.dataset.id = dataId
      box.setAttribute('aria-label', name)
      box.addEventListener('change', () => {
        change(box.checked)
        this.render()
      })
      return box
    }
    const element = el('div', 'part')
    if (what && now) {
      const bar = el('div', 'part-bar', el('span', 'grow', what))
      if (can) {
        const chosen = findings.filter(isOn)
        const all = tick(`All: ${what}`, `all ${id}`, chosen.length === findings.length, (on) => {
          for (const finding of findings) this.ticks.set(keyOf(finding), on)
        })
        all.indeterminate = chosen.length > 0 && chosen.length < findings.length
        const go = button('primary', [fixLabel(fix, chosen.length)], () =>
          this.dialog.show(kind, fix, chosen, now.hasBin, () => void this.fix(kind, fix, chosen.map(({ path }) => path))),
        )
        go.disabled = !chosen.length
        go.dataset.id = `fix ${id}`
        bar.prepend(all)
        bar.append(go)
      }
      element.append(bar)
    }
    const shown = this.shown.get(id) ?? PART
    const row = (finding: Finding): HTMLElement => {
      const key = keyOf(finding)
      const box = can ? tick(finding.name, `tick ${key}`, isOn(finding), (on) => this.ticks.set(key, on)) : el('span')
      return this.finding(kind, finding, box, !!now?.canIgnore)
    }
    element.append(el('ul', '', ...findings.slice(0, shown).map(row)))
    if (findings.length > shown) {
      const more = button('quiet more', [`Show ${Math.min(PART, findings.length - shown)} more of ${findings.length.toLocaleString('en')}`], () => {
        this.shown.set(id, shown + PART)
        this.render()
      })
      more.dataset.id = `more ${id}`
      element.append(more)
    }
    return element
  }

  private finding(kind: string, finding: Finding, box: HTMLElement, canIgnore: boolean): HTMLElement {
    const { name, path, text } = finding
    const show = button('quiet', ['Show'], () => void attempt(this.error, () => invoke('show_in_library', { path })))
    show.dataset.id = `show ${kind} ${path} ${text}`
    show.setAttribute('aria-label', `Show ${name} in Explorer`)
    const ignore = button('quiet', ['Ignore'], () => void this.ignore(kind, finding, true))
    ignore.dataset.id = `ignore ${kind} ${path} ${text}`
    ignore.setAttribute('aria-label', `Don’t tell of ${name} again`)
    const where = el('div', 'note muted path', place(path))
    where.title = path
    return el('li', '', box, el('div', 'what', el('div', '', name), where), change(finding), el('div', 'row-buttons', show, ...(canIgnore ? [ignore] : [])))
  }

  /** Changes the files that the user ticked and has seen in the dialog. */
  private async fix(kind: string, fix: Fix, paths: string[]): Promise<void> {
    let over = false
    let failed = ''
    this.error.hidden = true
    const work = invoke('fix_library', { kind, fix, paths }).catch((error: unknown) => (failed = String(error))).finally(() => (over = true))
    await this.watch(() => over)
    await work
    if (failed) [this.error.textContent, this.error.hidden] = [failed, false]
    for (const path of paths) this.ticks.delete(`${kind} ${fix} ${path}`)
    this.element.scrollIntoView({ block: 'start' })
    this.render()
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
      return el('li', '', el('div', 'grow', el('div', '', moment(taken)), el('div', 'note muted', `${count(books, 'book')}, ${count(files, 'file')}`)), remove)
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
