import { invoke } from '@tauri-apps/api/core'
import { pickInto } from './media/sources'
import { attempt, button, el, find, redraw, whenReleased } from './shared/dom'
import { FormDialog } from './shared/form-dialog'
import { icon } from './shared/icons'

type Service = 'jellyfin' | 'navidrome'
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
  service: Service
  url: string
  user?: string
  libraries: Library[]
}

interface LibraryRef {
  catalog: string
  library: string
}

interface Catalogs {
  catalogs: Catalog[]
  /** The library for what is new, of each kind that has one. */
  main: Partial<Record<Kind, LibraryRef>>
}

const SERVICES: Record<Service, { name: string; what: string; port: number }> = {
  jellyfin: { name: 'Jellyfin', what: 'Films, series and music', port: 8096 },
  navidrome: { name: 'Navidrome', what: 'Music', port: 4533 },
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

const counted = (count: number, one: string, many: string): string =>
  `${count.toLocaleString('en')} ${count === 1 ? one : many}`

/** What the page last heard of a catalog: an error, or what it waits for. */
type News = { waiting: string } | { error: string }

/** The page with the services that keep media in libraries, and where their folders are. */
export class CatalogsPage {
  readonly element = el('section', 'page wide')
  /** Why a change failed; it stays until the next one. */
  private readonly error = el('p', 'error')
  private readonly loadError = el('p', 'error')
  private readonly list = el('div', 'catalogs')
  private readonly empty = el('p', 'muted', 'No catalogs yet.')
  private readonly mains = el('section')
  private readonly folders = new NewFolders()
  private readonly connect = new ConnectDialog((id) => void this.look(id, true))
  private readonly place = new PlaceDialog(() => void this.load())
  private shown: Catalogs = { catalogs: [], main: {} }
  private readonly news = new Map<string, News>()

  constructor() {
    this.element.hidden = this.error.hidden = this.loadError.hidden = this.empty.hidden = true
    const add = button('primary', ['Add catalog…'], () => this.connect.show())
    this.element.append(
      el('div', 'page-head', el('h1', '', 'Catalogs'), add),
      el('p', 'muted', 'Services that keep your media in libraries. The agent looks in them for the library and folder a file belongs in.'),
      this.error,
      this.loadError,
      this.list,
      this.empty,
      this.mains,
      this.folders.element,
      el(
        'p',
        'note muted',
        'Keys and passwords are kept in Windows Credential Manager; the agent’s model doesn’t see them. Remove takes the catalog off this list and changes nothing in it.',
      ),
      this.connect.element,
      this.place.element,
    )
  }

  show(): void {
    this.element.hidden = false
    this.error.hidden = true
    void this.folders.load()
    void this.load().then(() => {
      for (const { id } of this.shown.catalogs) void this.look(id)
    })
  }

  hide(): void {
    this.element.hidden = true
    this.connect.hide()
    this.place.hide()
  }

  private load(): Promise<void> {
    return attempt(this.loadError, async () => {
      this.shown = await invoke<Catalogs>('catalogs')
      // One may have been removed while it was read.
      for (const id of this.news.keys()) if (!this.shown.catalogs.some((one) => one.id === id)) this.news.delete(id)
      await this.render()
    })
  }

  /** Reads a catalog's libraries again, and looks for the folders it hasn’t looked for yet. */
  private async look(id: string, isNew = false): Promise<void> {
    if (!isNew && this.isWaiting(id)) return
    try {
      if (!isNew) this.tell(id, { waiting: 'Connecting…' })
      if (isNew || (await invoke<boolean>('refresh_catalog', { id }))) {
        this.tell(id, { waiting: 'Looking for its folders…' })
        await this.load()
        await invoke('locate_folders', { id })
      }
      this.news.delete(id)
    } catch (error) {
      this.news.set(id, { error: String(error) })
    }
    await this.load()
  }

  private tell(id: string, news: News): void {
    this.news.set(id, news)
    void this.render()
  }

  private isWaiting(id: string): boolean {
    return 'waiting' in (this.news.get(id) ?? {})
  }

  private async render(): Promise<void> {
    await whenReleased()
    const { catalogs } = this.shown
    const idOf = (element: HTMLElement): string | undefined => element.dataset.id
    redraw(this.list, catalogs.map((catalog) => this.card(catalog)), idOf)
    this.empty.hidden = catalogs.length > 0
    this.folders.element.hidden = !catalogs.length
    const choices = PLACED.map((kind) => this.choice(kind)).filter((choice) => choice !== undefined)
    const note = el('p', 'muted', 'A film, a series or an artist that no library has yet goes here, unless another library is named for its country or genre.')
    redraw(this.mains, choices.length ? [el('h2', '', 'Main libraries'), note, el('div', 'cards', ...choices)] : [], idOf)
  }

  private card(catalog: Catalog): HTMLElement {
    const { id, service, url, libraries } = catalog
    const { name } = SERVICES[service]
    const waiting = this.isWaiting(id)
    const act = (label: string, run: () => void): HTMLButtonElement => {
      const control = button('', [label], run)
      control.dataset.id = `${label} ${id}`
      return control
    }
    const refresh = act('Refresh', () => void this.look(id))
    // Not `disabled`, which would take the keyboard's focus from it.
    refresh.setAttribute('aria-disabled', String(waiting))
    const news = this.news.get(id)
    const state =
      news === undefined
        ? el('span', 'good', `Connected · ${counted(libraries.length, 'library', 'libraries')}`)
        : 'error' in news
          ? el('span', 'warn', news.error)
          : news.waiting
    const controls = [
      ...(news && 'error' in news ? [act(service === 'jellyfin' ? 'Change key…' : 'Sign in…', () => this.connect.show(catalog))] : []),
      refresh,
      act('Remove', () => void this.remove(id)),
    ]
    const head = el(
      'div',
      'catalog-head',
      icon(service === 'jellyfin' ? 'video' : 'music'),
      el('div', 'card-text', el('b', '', name), el('div', 'note muted', `${url} · `, state)),
      ...controls,
    )
    const rows = libraries.flatMap((library) => library.folders.map((folder) => this.folderRow(catalog, library, folder)))
    const card = el('section', 'catalog', head, el('ul', '', ...rows))
    card.setAttribute('aria-label', name)
    return card
  }

  private folderRow(catalog: Catalog, library: Library, folder: Folder): HTMLElement {
    const { label, one, many } = KINDS[library.kind]
    const { server, here } = folder
    const change = button(here ? 'quiet' : '', [here ? 'Change…' : 'Show where…'], () => {
      void this.place.show(catalog, library, folder)
    })
    change.dataset.id = `place ${catalog.id} ${library.id} ${server}`
    change.setAttribute('aria-label', `${here ? 'Change' : 'Show'} where ${library.name} is`)
    const title = library.name.toLowerCase() === label.toLowerCase() ? [] : [el('span', 'mark', label)]
    return el(
      'li',
      '',
      el('div', '', el('b', '', library.name), ...title, el('div', 'note muted', `${server} on the server`)),
      here
        ? el('div', '', el('span', 'mono', here), el('div', 'note muted', library.count === undefined ? '' : counted(library.count, one, many)))
        : el('div', '', el('span', 'warn', 'Where is it on the network?'), el('div', 'note muted', 'Nothing can be put here until it is known.')),
      change,
    )
  }

  /** The choice of the main library of a kind, where there is more than one. */
  private choice(kind: (typeof PLACED)[number]): HTMLElement | undefined {
    const found = this.shown.catalogs.flatMap((catalog) =>
      catalog.libraries.filter((library) => takes(library, kind)).map((library) => ({ catalog, library })),
    )
    if (found.length < 2) return undefined
    const main = this.shown.main[kind]
    const select = el('select')
    select.dataset.id = `main ${kind}`
    select.append(...found.map(({ catalog, library }) => new Option(`${SERVICES[catalog.service].name} › ${library.name}`)))
    select.selectedIndex = found.findIndex(({ catalog, library }) => catalog.id === main?.catalog && library.id === main.library)
    select.addEventListener('change', () => {
      const { catalog, library } = found[select.selectedIndex]
      void this.choose(kind, { catalog: catalog.id, library: library.id })
    })
    return el('label', 'card', el('span', 'card-text', KINDS[kind].label), select)
  }

  private async choose(kind: Kind, library: LibraryRef): Promise<void> {
    await attempt(this.error, () => invoke('set_main_library', { kind, library }))
    await this.load()
  }

  private async remove(id: string): Promise<void> {
    await attempt(this.error, () => invoke('remove_catalog', { id }))
    await this.load()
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
  <label class="field">Address <input class="url" type="text" spellcheck="false" /></label>
  <p class="open note warn" hidden>Over http, what you enter below goes through the network unencrypted. At home that is usual; elsewhere use https.</p>
  <div class="field-pair">
    <label class="field user-field">User name <input class="user" type="text" spellcheck="false" /></label>
    <label class="field"><span class="secret-label"></span> <input class="secret" type="password" /></label>
  </div>
  <p class="about note muted"></p>
  <p class="note muted">It is kept in Windows Credential Manager. The agent’s model doesn’t see it.</p>
`

const ABOUT: Record<Service, string> = {
  jellyfin: 'Made in Jellyfin: Dashboard, API Keys. Such a key can read where the libraries’ folders are.',
  navidrome: 'It has to be an administrator: Navidrome tells nobody else where its folders are.',
}

/** The dialog that connects a service, or gives one another key or password. */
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
  private readonly services = new Map<Service, HTMLInputElement>()
  private readonly onConnected: (id: string) => void
  private service: Service = 'jellyfin'

  /** `onConnected` gets the catalog's id. */
  constructor(onConnected: (id: string) => void) {
    this.onConnected = onConnected
    for (const service of Object.keys(SERVICES) as Service[]) {
      const radio = el('input')
      radio.type = 'radio'
      radio.name = 'service'
      radio.addEventListener('change', () => this.choose(service))
      this.services.set(service, radio)
      const { name, what } = SERVICES[service]
      find(this.element, '.services').append(el('label', 'service', radio, el('span', '', el('b', '', name), el('span', 'note muted', what))))
    }
    this.url.addEventListener('input', () => this.warn())
  }

  /** Opens it for a new catalog, or for one that needs another key or password. */
  show(catalog?: Catalog): void {
    if (this.dialog.isBusy) return
    this.dialog.title = catalog ? `Sign in to ${SERVICES[catalog.service].name}` : 'Add catalog'
    find(this.element, '.services').hidden = catalog !== undefined
    this.url.value = catalog?.url ?? ''
    this.url.readOnly = catalog !== undefined
    this.user.value = catalog?.user ?? ''
    this.secret.value = ''
    this.choose(catalog?.service ?? 'jellyfin')
    this.dialog.show(catalog ? this.secret : this.url)
  }

  hide(): void {
    this.dialog.hide()
  }

  private choose(service: Service): void {
    this.service = service
    for (const [one, radio] of this.services) radio.checked = one === service
    this.url.placeholder = `http://computer:${SERVICES[service].port}`
    find(this.element, '.user-field').hidden = service === 'jellyfin'
    find(this.element, '.secret-label').textContent = service === 'jellyfin' ? 'API key' : 'Password'
    find(this.element, '.about').textContent = ABOUT[service]
    this.warn()
  }

  private warn(): void {
    const url = this.url.value.trim().toLowerCase()
    const isSafe = !url || url.startsWith('https://') || /^(http:\/\/)?(localhost|127\.0\.0\.1)([:/]|$)/.test(url)
    find(this.element, '.open').hidden = isSafe
  }

  private async run(): Promise<boolean> {
    const { service, url, user, secret } = this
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

  async show(catalog: Catalog, library: Library, { server, here }: Folder): Promise<void> {
    if (this.dialog.isBusy) return
    const folder = { id: catalog.id, library: library.id, server }
    this.folder = folder
    this.dialog.title = `Where is ${library.name}?`
    find(this.element, '.where').textContent = SERVICES[catalog.service].name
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
