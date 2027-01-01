import { invoke } from '@tauri-apps/api/core'
import { LibraryCheckPage, SnapshotsDialog } from './library-check'
import { day, done, type Snapshot } from './library-report'
import { pickInto } from './media/sources'
import { attempt, button, el, find, redraw, whenReleased } from './shared/dom'
import { FormDialog } from './shared/form-dialog'
import { count } from './shared/format'
import { icon, type IconName } from './shared/icons'

/** A service that a catalog can be of, as it describes itself. */
interface Service {
  id: string
  label: string
  what: string
  port: number
  icon: IconName
  /** Someone signs in with a name, not a key alone. */
  hasUser: boolean
  /** What the secret is called: a key or a password. */
  secret: string
  help: string
  /** It is a folder, and nobody signs in to it. */
  isFolder: boolean
  /** It isn't turned off in System > Modules. */
  on: boolean
}

/** What a library is for; `mixed` has films and series. */
type Kind = 'films' | 'series' | 'music' | 'mixed'

interface Folder {
  /** Its path as the server has it. */
  server: string
  /** The same folder as this computer sees it, once that is known. */
  here?: string
}

interface Library {
  id: string
  name: string
  kind: Kind
  count?: number
  folders: Folder[]
}

interface Catalog {
  id: string
  /** The id of its service. */
  service: string
  url: string
  user?: string
  libraries: Library[]
  /** Of a Calibre library: `url` is its folder. */
  books?: { library: string; count: number }
}

interface LibraryRef {
  catalog: string
  library: string
}

interface Catalogs {
  services: Service[]
  catalogs: Catalog[]
  /** The library for what is new, of each kind that has one. */
  main: Partial<Record<Kind, LibraryRef>>
}

/** Each kind's name, and what is counted in its libraries. */
const KINDS: Record<Kind, { label: string; one: string; many: string }> = {
  films: { label: 'Films', one: 'film', many: 'films' },
  series: { label: 'Series', one: 'series', many: 'series' },
  music: { label: 'Music', one: 'track', many: 'tracks' },
  mixed: { label: 'Films and series', one: 'title', many: 'titles' },
}

/** The kinds of files that go into libraries. */
const PLACED = ['films', 'series', 'music'] as const
const takes = (library: Library, kind: Kind): boolean =>
  library.kind === kind || (library.kind === 'mixed' && kind !== 'music')

/** What the page last heard of a catalog: an error, or what it waits for. */
type News = { waiting: string } | { error: string }

/** The page with what keeps media in libraries: services with their folders here, and Calibre libraries. */
export class CatalogsPage {
  private readonly page = el('section', 'page wide')
  private readonly check = new LibraryCheckPage({ back: () => void this.load(), changed: () => void this.render() })
  private readonly snapshotsDialog = new SnapshotsDialog(() => void this.readSnapshots().then(() => this.render()))
  readonly element = el('div', 'pages', this.page, this.check.element)
  /** Why a change failed; it stays until the next one. */
  private readonly error = el('p', 'error')
  private readonly loadError = el('p', 'error')
  private readonly list = el('div', 'catalogs')
  private readonly empty = el('p', 'muted', 'No catalogs yet.')
  private readonly mains = el('section')
  private readonly folders = new NewFolders()
  private readonly connect = new ConnectDialog((id) => void (id ? this.look(id, true) : this.read()))
  private readonly place = new PlaceDialog(() => void this.read())
  private readonly add = button('primary', ['Add catalog…'], () => this.connect.show(this.shown.services.filter(({ on }) => on)))
  private shown: Catalogs = { services: [], catalogs: [], main: {} }
  private readonly news = new Map<string, News>()
  /** The snapshots of each Calibre library, the oldest first. */
  private readonly snapshots = new Map<string, Snapshot[]>()

  constructor() {
    this.error.hidden = this.loadError.hidden = this.empty.hidden = true
    this.page.append(
      el('div', 'page-head', el('h1', '', 'Catalogs'), this.add),
      el('p', 'muted', 'What keeps your media in libraries: services on a server, and Calibre in a folder. The agent looks in the services for the library and folder a file belongs in.'),
      this.error,
      this.loadError,
      this.list,
      this.empty,
      this.mains,
      this.folders.element,
      el(
        'p',
        'note muted',
        'Media Desk never writes the database of a Calibre library, and changes its files only when you tell it to after a check. Keys and passwords of services are kept in Windows Credential Manager; the agent’s model doesn’t see them. Remove takes the catalog off this list and changes nothing in it.',
      ),
      this.connect.element,
      this.place.element,
      this.snapshotsDialog.element,
    )
  }

  async load(): Promise<void> {
    this.error.hidden = true
    this.check.element.hidden = true
    this.page.hidden = false
    void this.folders.load()
    await Promise.all([this.read(), this.check.load().catch(console.error)])
    for (const catalog of this.shown.catalogs) if (this.serviceOf(catalog)?.on) void this.look(catalog.id)
  }

  /** Closes what is open when another page is shown. */
  leave(): void {
    this.connect.hide()
    this.place.hide()
    this.snapshotsDialog.hide()
    this.check.leave()
  }

  private read(): Promise<void> {
    return attempt(this.loadError, async () => {
      this.shown = await invoke<Catalogs>('catalogs')
      // One may have been removed while it was read.
      for (const id of this.news.keys()) if (!this.shown.catalogs.some((one) => one.id === id)) this.news.delete(id)
      await this.readSnapshots()
      await this.render()
    })
  }

  private async readSnapshots(): Promise<void> {
    const libraries = this.shown.catalogs.filter(({ books }) => books)
    await Promise.all(libraries.map(async ({ id }) => this.snapshots.set(id, await invoke<Snapshot[]>('snapshots', { id }))))
  }

  /** Shows the check of a library in place of the catalogs; `show` has it begin, or opens the last one. */
  private openCheck(show: () => Promise<void>): void {
    this.leave()
    this.page.hidden = true
    void show().catch(console.error)
  }

  private async checkCopy({ id, url }: Catalog): Promise<void> {
    await attempt(this.error, async () => {
      const copy = await invoke<string | null>('pick_folder')
      if (copy) this.openCheck(() => this.check.start(id, url, copy))
    })
  }

  /** Reads a catalog's libraries again, and looks for the folders it hasn’t looked for yet. */
  private async look(id: string, isNew = false): Promise<void> {
    if (!isNew && this.isWaiting(id)) return
    try {
      if (!isNew) this.tell(id, { waiting: this.shown.catalogs.some((one) => one.id === id && one.books) ? 'Reading it…' : 'Connecting…' })
      if (isNew || (await invoke<boolean>('refresh_catalog', { id }))) {
        this.tell(id, { waiting: 'Looking for its folders…' })
        await this.read()
        await invoke('locate_folders', { id })
      }
      this.news.delete(id)
    } catch (error) {
      this.news.set(id, { error: String(error) })
    }
    await this.read()
  }

  private tell(id: string, news: News): void {
    this.news.set(id, news)
    void this.render()
  }

  private isWaiting(id: string): boolean {
    return 'waiting' in (this.news.get(id) ?? {})
  }

  /** The service of a catalog; `undefined` when this app has none like it. */
  private serviceOf({ service }: Catalog): Service | undefined {
    return this.shown.services.find(({ id }) => id === service)
  }

  private async render(): Promise<void> {
    await whenReleased()
    const { services, catalogs } = this.shown
    this.add.hidden = !services.some(({ on }) => on)
    this.empty.textContent = this.add.hidden ? 'Every service is turned off in System, under Modules.' : 'No catalogs yet.'
    const idOf = (element: HTMLElement): string | undefined => element.dataset.id
    redraw(this.list, catalogs.map((catalog) => this.card(catalog)), idOf)
    this.empty.hidden = catalogs.length > 0
    // Files are put only into the libraries of services.
    this.folders.element.hidden = catalogs.every(({ books }) => books)
    const choices = PLACED.map((kind) => this.choice(kind)).filter((choice) => choice !== undefined)
    const note = el('p', 'muted', 'A film, a series or an artist that no library has yet goes here, unless another library is named for its country or genre.')
    redraw(this.mains, choices.length ? [el('h2', '', 'Main libraries'), note, el('div', 'cards', ...choices)] : [], idOf)
  }

  private card(catalog: Catalog): HTMLElement {
    const { id, url, libraries, books } = catalog
    const service = this.serviceOf(catalog)
    const name = service?.label ?? catalog.service
    const waiting = this.isWaiting(id)
    const act = (label: string, run: () => void): HTMLButtonElement => {
      const control = button('', [label], run)
      control.dataset.id = `${label} ${id}`
      return control
    }
    const head = (state: string | HTMLElement, ...controls: HTMLElement[]): HTMLElement =>
      el(
        'div',
        `catalog-head${books ? ' of-books' : ''}`,
        icon(service?.icon ?? 'network'),
        el('div', 'card-text', el('b', '', name), el('div', 'note muted', `${url} · `, state)),
        ...controls,
        act('Remove', () => void this.remove(id)),
      )
    const card = (...content: HTMLElement[]): HTMLElement => {
      const card = el('section', 'catalog', ...content)
      card.setAttribute('aria-label', name)
      return card
    }
    if (!service?.on) {
      return card(head(service ? 'Turned off in System, under Modules' : 'This version of Media Desk doesn’t know this service'))
    }
    const news = this.news.get(id)
    if (books) {
      const state = news && 'error' in news ? el('span', 'warn', `${count(books.count, 'book')} · ${news.error}`) : el('span', 'good', count(books.count, 'book'))
      return card(head(state, ...this.checkButtons(catalog, act)), this.libraryRow(catalog))
    }
    const refresh = act('Refresh', () => void this.look(id))
    // Not `disabled`, which would take the keyboard's focus from it.
    refresh.setAttribute('aria-disabled', String(waiting))
    const state =
      news === undefined
        ? el('span', 'good', `Connected · ${count(libraries.length, 'library', 'libraries')}`)
        : 'error' in news
          ? el('span', 'warn', news.error)
          : news.waiting
    const controls = [
      ...(news && 'error' in news ? [act(service.hasUser ? 'Sign in…' : 'Change key…', () => this.connect.show([service], catalog))] : []),
      refresh,
    ]
    const rows = libraries.flatMap((library) => library.folders.map((folder) => this.folderRow(catalog, library, folder)))
    return card(head(state, ...controls), el('ul', '', ...rows))
  }

  /** What can be done with a Calibre library: one is checked at a time, and it may be this one. */
  private checkButtons(catalog: Catalog, act: (label: string, run: () => void) => HTMLButtonElement): HTMLButtonElement[] {
    const { id, url } = catalog
    const { check } = this.check
    if (check?.running) return check.catalog === id ? [act('Show the check', () => this.openCheck(() => this.check.show()))] : []
    const begin = act('Check library', () => this.openCheck(() => this.check.start(id, url, null)))
    begin.classList.add('primary')
    return [begin, act('Check a copy…', () => void this.checkCopy(catalog))]
  }

  /** The last check of a Calibre library, and its last snapshot. */
  private libraryRow({ id }: Catalog): HTMLElement {
    const { check } = this.check
    const kept = this.snapshots.get(id) ?? []
    const last = kept.at(-1)
    const lines: HTMLElement[] = []
    const buttons: HTMLElement[] = []
    const quiet = (label: string, run: () => void): void => {
      const control = button('quiet', [label], run)
      control.dataset.id = `${label} ${id}`
      buttons.push(control)
    }
    if (check?.catalog === id) {
      const what = check.copyOf ? 'The copy' : 'The library'
      if (check.running) lines.push(el('div', '', `${what} is being ${check.fixing ? 'fixed' : 'checked'}: ${Math.floor(done(check.progress, !!check.fixing) * 100)}%`))
      else {
        const brief = this.check.brief
        lines.push(el('div', '', brief ? `${what} was checked: ${brief}` : `${what} couldn’t be checked`))
        quiet('Show result', () => this.openCheck(() => this.check.show()))
      }
    }
    if (last) {
      const many = kept.length === 1 ? 'It is the only one kept.' : `${kept.length} snapshots are kept.`
      lines.push(el('div', '', `Last snapshot: ${day(last.taken)}`), el('div', 'note muted', `${count(last.books, 'book')}, ${count(last.files, 'file')}. ${many}`))
      quiet('Snapshots…', () => void this.snapshotsDialog.show(id))
    } else lines.push(el('div', 'muted', 'No snapshot yet. One can be saved after a check.'))
    return el('div', 'library-row', el('div', 'grow', ...lines), ...buttons)
  }

  private folderRow(catalog: Catalog, library: Library, folder: Folder): HTMLElement {
    const { label, one, many } = KINDS[library.kind]
    const { server, here } = folder
    const change = button(here ? 'quiet' : '', [here ? 'Change…' : 'Show where…'], () => {
      void this.place.show(this.serviceOf(catalog)?.label ?? '', catalog, library, folder)
    })
    change.dataset.id = `place ${catalog.id} ${library.id} ${server}`
    change.setAttribute('aria-label', `${here ? 'Change' : 'Show'} where ${library.name} is`)
    const title = library.name.toLowerCase() === label.toLowerCase() ? [] : [el('span', 'mark', label)]
    return el(
      'li',
      '',
      el('div', '', el('b', '', library.name), ...title, el('div', 'note muted', `${server} on the server`)),
      here
        ? el('div', '', el('span', 'mono', here), el('div', 'note muted', library.count === undefined ? '' : count(library.count, one, many)))
        : el('div', '', el('span', 'warn', 'Where is it on the network?'), el('div', 'note muted', 'Nothing can be put here until it is known.')),
      change,
    )
  }

  /** The choice of the main library of a kind, where there is more than one. */
  private choice(kind: (typeof PLACED)[number]): HTMLElement | undefined {
    const on = this.shown.catalogs.filter((catalog) => this.serviceOf(catalog)?.on)
    const found = on.flatMap((catalog) =>
      catalog.libraries.filter((library) => takes(library, kind)).map((library) => ({ catalog, library })),
    )
    if (found.length < 2) return undefined
    const main = this.shown.main[kind]
    const select = el('select')
    select.dataset.id = `main ${kind}`
    select.append(...found.map(({ catalog, library }) => new Option(`${this.serviceOf(catalog)?.label} › ${library.name}`)))
    select.selectedIndex = found.findIndex(({ catalog, library }) => catalog.id === main?.catalog && library.id === main.library)
    select.addEventListener('change', () => {
      const { catalog, library } = found[select.selectedIndex]
      void this.choose(kind, { catalog: catalog.id, library: library.id })
    })
    return el('label', 'card', el('span', 'card-text', KINDS[kind].label), select)
  }

  private async choose(kind: Kind, library: LibraryRef): Promise<void> {
    await attempt(this.error, () => invoke('set_main_library', { kind, library }))
    await this.read()
  }

  private async remove(id: string): Promise<void> {
    await attempt(this.error, () => invoke('remove_catalog', { id }))
    // Its check went with it, and the next catalog may get its id.
    await this.check.load().catch(console.error)
    await this.read()
  }
}

type Templates = Record<(typeof PLACED)[number], string>

const FIELDS: Templates = {
  films: '{n} title, {y} year',
  series: '{n} title, {y} year, {s} season',
  music: '{artist}, {album}',
}

/** How new folders in the libraries are named. */
class NewFolders {
  readonly element = el('section')
  private readonly error = el('p', 'error')
  private readonly inputs = {} as Record<keyof Templates, HTMLInputElement>
  private readonly samples = {} as Record<keyof Templates, HTMLElement>
  /** Counts the questions: a late answer to an earlier one is dropped. */
  private turn = 0

  constructor() {
    this.error.hidden = this.element.hidden = true
    const rows = PLACED.map((kind) => {
      const input = (this.inputs[kind] = el('input', 'mono'))
      input.spellcheck = false
      input.addEventListener('input', () => void this.read(this.typed).catch(console.error))
      const sample = (this.samples[kind] = el('span', 'note'))
      return el('label', 'card template', el('span', '', KINDS[kind].label), input, el('span', 'note muted', FIELDS[kind]), sample)
    })
    const form = el('form', 'cards', ...rows, el('div', '', el('button', '', 'Save')))
    form.autocomplete = 'off'
    form.addEventListener('submit', (event) => {
      event.preventDefault()
      void attempt(this.error, async () => {
        await invoke('set_new_folders', { templates: this.typed })
        await this.fill()
      })
    })
    const note = 'The agent follows the way a library is laid out. Where there is nothing to follow, new folders are named like this. An empty field goes back to the usual one.'
    this.element.append(el('h2', '', 'New folders'), el('p', 'muted', note), this.error, form)
  }

  /** Fills in the templates in use. */
  load(): Promise<void> {
    return attempt(this.error, () => this.fill())
  }

  private get typed(): Templates {
    const { films, series, music } = this.inputs
    return { films: films.value, series: series.value, music: music.value }
  }

  private async fill(): Promise<void> {
    const templates = await this.read(null)
    for (const kind of PLACED) this.inputs[kind].value = templates[kind]
  }

  /** Shows what the templates make of made-up media; `null` stands for those in use. */
  private async read(typed: Templates | null): Promise<Templates> {
    const turn = ++this.turn
    type Answer = { templates: Templates; samples: Record<keyof Templates, { Ok: string } | { Err: string }> }
    const { templates, samples } = await invoke<Answer>('new_folders', { templates: typed })
    if (turn !== this.turn) return templates
    for (const kind of PLACED) {
      const sample = samples[kind]
      this.samples[kind].textContent = 'Ok' in sample ? sample.Ok : `This can’t be used: ${sample.Err}`
      this.samples[kind].classList.toggle('error', 'Err' in sample)
    }
    return templates
  }
}

const CONNECT_FIELDS = `
  <div class="services" role="radiogroup" aria-label="Service"></div>
  <label class="field folder-field">Folder
    <span><input class="folder" type="text" spellcheck="false" /><button type="button" class="browse">Browse…</button></span>
  </label>
  <label class="field url-field">Address <input class="url" type="text" spellcheck="false" /></label>
  <p class="open note warn" hidden>Over http, what you enter below goes through the network unencrypted. At home that is usual; elsewhere use https.</p>
  <div class="field-pair">
    <label class="field user-field">User name <input class="user" type="text" spellcheck="false" /></label>
    <label class="field"><span class="secret-label"></span> <input class="secret" type="password" /></label>
  </div>
  <p class="about note muted"></p>
  <p class="kept note muted">It is kept in Windows Credential Manager. The agent’s model doesn’t see it.</p>
`

/** The dialog that connects a service, or gives one another key or password. It adds a Calibre library too. */
class ConnectDialog {
  private readonly dialog = new FormDialog({
    title: 'Add catalog',
    fields: CONNECT_FIELDS,
    submit: ['Connect', 'Connecting…'],
    run: () => this.run(),
    // It isn't left lying in a field.
    onHide: () => (this.secret.value = ''),
  })
  readonly element = this.dialog.element
  private readonly url = this.dialog.input('.url')
  private readonly user = this.dialog.input('.user')
  private readonly secret = this.dialog.input('.secret')
  private readonly folder = this.dialog.input('.folder')
  private readonly onConnected: (id: string | null) => void
  private service = ''
  private isFolder = false

  /** `onConnected` gets the catalog's id, or `null` for a folder: there is nothing to look for in it. */
  constructor(onConnected: (id: string | null) => void) {
    this.onConnected = onConnected
    this.url.addEventListener('input', () => this.warn())
    find(this.element, '.browse').addEventListener('click', () => void this.dialog.attempt(() => pickInto(this.folder)))
  }

  /** Opens it for a new catalog of one of the services, or for one that needs another key or password. */
  show(services: Service[], catalog?: Catalog): void {
    if (this.dialog.isBusy) return
    this.dialog.title = catalog ? `Sign in to ${services[0].label}` : 'Add catalog'
    const choice = find(this.element, '.services')
    choice.hidden = catalog !== undefined
    choice.replaceChildren(...services.map((service, i) => this.option(service, i === 0)))
    this.url.value = catalog?.url ?? ''
    this.url.readOnly = catalog !== undefined
    this.user.value = catalog?.user ?? ''
    this.secret.value = this.folder.value = ''
    this.choose(services[0])
    this.dialog.show(catalog ? this.secret : this.isFolder ? this.folder : this.url)
  }

  hide(): void {
    this.dialog.hide()
  }

  private option(service: Service, checked: boolean): HTMLElement {
    const radio = el('input')
    radio.type = 'radio'
    radio.name = 'service'
    radio.checked = checked
    radio.addEventListener('change', () => this.choose(service))
    return el('label', 'service', radio, el('span', '', el('b', '', service.label), el('span', 'note muted', service.what)))
  }

  private choose({ id, port, hasUser, secret, help, isFolder }: Service): void {
    this.service = id
    this.isFolder = isFolder
    this.dialog.submitLabels = isFolder ? ['Add', 'Reading it…'] : ['Connect', 'Connecting…']
    find(this.element, '.folder-field').hidden = !isFolder
    for (const part of ['.url-field', '.field-pair', '.kept']) find(this.element, part).hidden = isFolder
    this.url.placeholder = `http://computer:${port}`
    find(this.element, '.user-field').hidden = !hasUser
    find(this.element, '.secret-label').textContent = secret
    find(this.element, '.about').textContent = help
    this.warn()
  }

  private warn(): void {
    const url = this.url.value.trim().toLowerCase()
    const isSafe = !url || url.startsWith('https://') || /^(http:\/\/)?(localhost|127\.0\.0\.1)([:/]|$)/.test(url)
    find(this.element, '.open').hidden = isSafe || this.isFolder
  }

  private async run(): Promise<boolean> {
    const { service, url, user, secret } = this
    if (this.isFolder) {
      const added = await invoke<boolean>('add_calibre', { path: this.folder.value })
      if (added) this.onConnected(null)
      return added
    }
    const id = await invoke<string>('connect_catalog', { service, url: url.value, user: user.value, secret: secret.value })
    this.onConnected(id)
    return true
  }
}

const PLACE_FIELDS = `
  <p class="muted"><span class="where"></span> keeps this library in <span class="server mono"></span> on its server. Choose the same folder as this computer sees it.</p>
  <label class="field">Folder
    <span><input class="path" type="text" spellcheck="false" /><button type="button" class="browse">Browse…</button></span>
  </label>
  <p class="note muted">The service’s files are looked for in it. If the folder needs a name and password, Windows asks for them.</p>
`

/** The dialog that says where a library's folder is as this computer sees it. */
class PlaceDialog {
  private readonly dialog = new FormDialog({
    title: '',
    fields: PLACE_FIELDS,
    submit: ['Use this folder', 'Checking…'],
    run: () => this.run(),
  })
  readonly element = this.dialog.element
  private readonly path = this.dialog.input('.path')
  private readonly onPlaced: () => void
  private folder = { id: '', library: '', server: '' }

  constructor(onPlaced: () => void) {
    this.onPlaced = onPlaced
    find(this.element, '.browse').addEventListener('click', () => void this.dialog.attempt(() => pickInto(this.path)))
  }

  /** `service` is the name of the catalog's. */
  async show(service: string, catalog: Catalog, library: Library, { server, here }: Folder): Promise<void> {
    if (this.dialog.isBusy) return
    const folder = { id: catalog.id, library: library.id, server }
    this.folder = folder
    this.dialog.title = `Where is ${library.name}?`
    find(this.element, '.where').textContent = service
    find(this.element, '.server').textContent = server
    this.path.value = here ?? ''
    this.path.placeholder = here ? '' : 'Looking for it…'
    this.dialog.show(this.path)
    if (here) return
    const likely = await invoke<string | null>('suggest_folder', folder).catch(() => null)
    // It may be open for another folder by now.
    if (this.folder !== folder) return
    this.path.placeholder = '\\\\computer\\folder'
    // What was typed meanwhile stays.
    if (likely && !this.path.value) this.path.value = likely
  }

  hide(): void {
    this.dialog.hide()
  }

  private async run(): Promise<boolean> {
    const placed = await invoke<boolean>('place_folder', { ...this.folder, path: this.path.value })
    if (placed) this.onPlaced()
    return placed
  }
}
