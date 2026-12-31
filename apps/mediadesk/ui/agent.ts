import { invoke } from '@tauri-apps/api/core'
import { files } from './shared/format'
import { listen } from '@tauri-apps/api/event'
import { ChangeList } from './shared/changes'
import { PlacesDialog, type Plan, type Progress } from './places'
import { attempt, button, el, find } from './shared/dom'
import { splitLinks } from './links'
import { EDIT_TAGS, isOn, onModules, WEB_SEARCH } from './shared/modules'
import type { Entry, Outcome, Preview } from './shared/types'

const TEMPLATE = `
  <header class="agent-head">
    <select class="model" aria-label="Model" hidden></select>
    <button type="button" class="new quiet">New chat</button>
    <button type="button" class="undo quiet">Undo last</button>
  </header>
  <p class="error" hidden></p>
  <div class="agent-notice" hidden>
    <p>The names of the files you select, with their folders inside the added ones, go to the provider of the model
      chosen above. Titles go to the databases in the settings<span class="agent-notice-web">,
      and what they don't have is searched for on the web, with Tavily</span>. The files themselves stay here.</p>
    <p class="agent-notice-catalogs">To find places in your catalogs, the names of their libraries and of folders and
      files in them go to that provider too, and so do the tags of the music you select.</p>
    <p class="agent-notice-tags">To find names and tags for music, the title, artist, album and track number in the files
      you select go to that provider too. Artists and albums go to the databases in the settings.</p>
    <button type="button" class="accept primary">I understand</button>
  </div>
  <div class="agent-log" role="log"></div>
  <form class="agent-form" autocomplete="off">
    <p class="agent-about">
      <span class="about"></span>
      <button type="button" class="propose">Propose names</button>
      <button type="button" class="put">Put into a catalog</button>
    </p>
    <textarea rows="2" aria-label="Message to the agent" placeholder="Ask about the files, or say how to name them or where to put them"></textarea>
    <p class="agent-send">
      <button type="submit" class="send primary">Send</button>
      <button type="button" class="stop" hidden>Stop</button>
    </p>
  </form>
`

/** The most files one request may be about; Media Desk checks it too. */
const MOST_FILES = 200
const INSTALL = 'https://pi.dev/docs/latest/quickstart'

interface Model {
  provider: string
  id: string
  name: string
}

interface Opened {
  installed: boolean
  models: Model[]
  model?: Model
}

interface Settings {
  accepted: boolean
  acceptedCatalogs: boolean
  acceptedTags: boolean
  undo: string | null
}

type News =
  | { type: 'message' | 'retry' | 'settled' }
  | { type: 'text' | 'note'; text: string }
  | { type: 'tool'; name: string; about: string }
  | { type: 'error' | 'ended'; error: string }

/** What the agent does while it uses a tool. */
const DOES: Record<string, string> = {
  mediadesk_selection: 'Looks at the selected files',
  mediadesk_lookup: 'Searches',
  mediadesk_web: 'Searches the web',
  mediadesk_propose: 'Proposes changes',
  mediadesk_catalogs: 'Looks at your catalogs',
  mediadesk_find: 'Looks in the libraries',
  mediadesk_place: 'Proposes places',
}

interface PanelOptions {
  /** Brings the panel in sight. */
  reveal: () => void
  /** Runs when files may have other names. */
  onRenamed: () => void
}

/** The agent's panel: a chat with Pi about the files chosen in Media, and the names and places it proposes. */
export class AgentPanel {
  readonly element = el('section', 'agent')
  private readonly error: HTMLElement
  private readonly notice: HTMLElement
  private readonly log: HTMLElement
  private readonly form: HTMLFormElement
  private readonly about: HTMLElement
  private readonly text: HTMLTextAreaElement
  private readonly model: HTMLSelectElement
  private readonly options: PanelOptions
  /** The files chosen since the last message; `null` when they are the same. */
  private chosen: string[] | null = null
  private hasFiles = false
  /** Counts the starts and ends of Pi, so that a late answer to an earlier one is dropped. */
  private turn = 0
  /** The model Pi uses, as the picker's value. */
  private used = ''
  /** Pi is being started. */
  private opening = false
  /** Pi has ended by itself; the log says so, and offers to start again. */
  private ended = false
  /** Pi runs and can be asked. */
  private ready = false
  private busy = false
  /** Pi is being given another model: nothing is sent until it is clear which one serves. */
  private switching = false
  private accepted = false
  /** Names from the catalogs may go to the model too. */
  private acceptedCatalogs = false
  /** The tags of music may. */
  private acceptedTags = false
  /** What the user asked for, while it waits until they have read the notice. */
  private waiting: 'places' | 'tags' | null = null
  /** Some of the files chosen have tags. */
  private hasTags = false
  private readonly places = new PlacesDialog((outcome, keep) => this.placed(outcome, keep))
  /** The file being changed or moved back now. */
  private progress: HTMLElement | null = null
  /** What can be undone. */
  private last: string | null = null
  private undoing = false
  /** The message being written. */
  private message: HTMLElement | null = null
  /** The last error shown: Pi may still try again. */
  private failure: HTMLElement | null = null
  /** Lets go of the names shown: others took their place. */
  private retire: () => void = () => {}

  constructor(options: PanelOptions) {
    this.options = options
    this.element.innerHTML = TEMPLATE
    // Places may be proposed while the panel is out of sight.
    document.body.append(this.places.element)
    this.error = find(this.element, '.error')
    this.notice = find(this.element, '.agent-notice')
    this.log = find(this.element, '.agent-log')
    this.form = find<HTMLFormElement>(this.element, 'form')
    this.about = find(this.element, '.about')
    this.text = find<HTMLTextAreaElement>(this.element, 'textarea')
    this.model = find<HTMLSelectElement>(this.element, '.model')
    this.onClick('.new', () => this.startAnew())
    this.onClick('.undo', () => (this.undoing ? attempt(this.error, () => invoke('place_stop')) : this.undo()))
    this.onClick('.accept', () => this.accept())
    this.onClick('.propose', () => this.propose())
    this.onClick('.put', () => this.findPlaces())
    this.onClick('.stop', () => attempt(this.error, () => invoke('agent_abort')))
    this.model.addEventListener('change', () => void this.switchModel())
    this.form.addEventListener('submit', (event) => {
      event.preventDefault()
      void this.send(this.text.value.trim())
    })
    this.text.addEventListener('keydown', (event) => {
      if (event.key !== 'Enter' || event.shiftKey || event.isComposing) return
      event.preventDefault()
      this.form.requestSubmit()
    })
    listen<News>('agent', ({ payload }) => this.hear(payload)).catch(console.error)
    listen<{ preview: Preview; why: Record<string, string> }>('agent-names', ({ payload }) =>
      this.showNames(payload.preview, payload.why),
    ).catch(console.error)
    listen<Plan>('agent-places', ({ payload }) => this.places.show(payload)).catch(console.error)
    listen<Progress>('agent-progress', ({ payload }) => this.showProgress(payload)).catch(console.error)
    onModules(() => this.render())
    this.choose('', [])
    this.chosen = null
  }

  /** Reads what the user has agreed to, and what can be undone. */
  private async load(): Promise<void> {
    const { accepted, acceptedCatalogs, acceptedTags, undo } = await invoke<Settings>('agent_settings')
    this.accepted = accepted
    this.acceptedCatalogs = acceptedCatalogs
    this.acceptedTags = acceptedTags
    this.last = undo
    this.render()
  }

  /** The panel came in sight: Pi starts with it, unless the log still has to say why it ended. */
  shown(): void {
    // What was added out of sight didn't scroll.
    this.follow()
    if (!this.opening && !this.ended) void this.open()
  }

  /** Opens the panel for these files; `what` says which they are. With `put` the agent looks for their places in the catalogs. */
  ask(what: string, entries: Entry[], put = false): void {
    const opened = this.open()
    this.options.reveal()
    void opened.then(() => {
      if (!this.ready) return
      if (entries.length > MOST_FILES) {
        this.error.textContent = `${what} has ${files(entries.length)}: the most at once is ${MOST_FILES}. Choose fewer.`
        this.error.hidden = false
        return
      }
      this.choose(what, entries)
      if (put) this.findPlaces()
    })
  }

  /** What the button asks the agent for. */
  private get proposes(): string {
    return this.hasTags && isOn(EDIT_TAGS) ? 'Propose names and tags' : 'Propose names'
  }

  private propose(): void {
    const message = `${this.proposes} for the selected files.`
    // Names for music are made of its tags too.
    if (this.hasTags) this.request('tags', this.acceptedTags, message)
    else void this.send(message)
  }

  private findPlaces(): void {
    this.request('places', this.acceptedCatalogs, 'Find places in my catalogs for the selected files.')
  }

  /** Sends the message, once the user has read what goes to the model with it. */
  private request(what: 'places' | 'tags', accepted: boolean, message: string): void {
    if (this.busy) {
      this.error.textContent = 'The agent is answering. Wait until it is done, or stop it.'
      this.error.hidden = false
      return
    }
    this.waiting = this.accepted && accepted ? null : what
    this.render()
    if (!this.waiting) void this.send(message)
  }

  private onClick(selector: string, run: () => unknown): void {
    find(this.element, selector).addEventListener('click', () => void run())
  }

  private choose(what: string, entries: Entry[]): void {
    this.chosen = entries.map(({ key }) => key)
    this.waiting = null
    this.hasFiles = entries.length > 0
    this.hasTags = entries.some(({ tags }) => tags)
    this.about.textContent = this.hasFiles
      ? `About ${what}${entries.length > 1 ? `: ${files(entries.length)}` : ''}`
      : 'Choose files with “Ask the agent…” in the menu of a file or a folder in Media.'
    this.render()
    if (this.hasFiles) this.text.focus()
  }

  /** Starts Pi if the panel is in sight without it, such as when it wasn't found; one out of sight does so when shown. */
  retry(): void {
    if (this.element.checkVisibility()) void this.open()
  }

  private async open(): Promise<void> {
    if (this.ready) return
    const turn = ++this.turn
    this.opening = true
    this.ended = false
    this.empty()
    await attempt(this.error, async () => {
      await this.load()
      if (turn !== this.turn) return
      const { installed, models, model } = await invoke<Opened>('agent_open')
      if (turn !== this.turn) return
      if (!installed) throw `Pi Coding Agent wasn't found. Choose it in System, under Programs, or install it and choose a model in it first: ${INSTALL}`
      this.showModels(models, model)
      this.ready = true
    })
    if (turn === this.turn) this.opening = false
    this.render()
  }

  /** Pi is gone, and the chat with it. */
  private end(): void {
    this.turn++
    this.opening = this.ready = this.busy = false
    this.empty()
  }

  private empty(): void {
    this.log.replaceChildren()
    this.message = this.failure = null
    this.retire = () => {}
    this.choose('', [])
    // Nothing chosen is what a new chat starts with.
    this.chosen = null
  }

  private startAnew(): Promise<void> {
    // Until the new chat has the model shown, nothing is sent.
    this.switching = true
    this.render()
    return attempt(this.error, async () => {
      try {
        await invoke('agent_new')
      } finally {
        this.switching = false
        this.render()
      }
      this.empty()
    })
  }

  private async accept(): Promise<void> {
    const { waiting } = this
    let done = false
    await attempt(this.error, async () => {
      await invoke('accept_agent', { catalogs: waiting === 'places', tags: waiting === 'tags' })
      await this.load()
      done = true
    })
    if (!done || waiting !== this.waiting) return
    if (waiting === 'places') this.findPlaces()
    if (waiting === 'tags') this.propose()
  }

  /** Gives Pi the model picked, and keeps it for the next starts. */
  private async switchModel(): Promise<void> {
    const { turn } = this
    const picked = this.model.value
    const model = JSON.parse(picked) as Pick<Model, 'provider' | 'id'>
    this.switching = true
    this.render()
    await attempt(this.error, async () => {
      try {
        await invoke('agent_set_model', { model })
        if (turn === this.turn) this.used = picked
      } finally {
        // The picker says which provider gets the names.
        this.model.value = this.used
        this.switching = false
        this.render()
      }
      await invoke('keep_agent_model', { model })
    })
  }

  private showModels(models: Model[], current?: Model): void {
    const same = (a: Model): boolean => a.provider === current?.provider && a.id === current.id
    const option = (model: Model): HTMLOptionElement => {
      const { provider, id, name } = model
      return new Option(name, JSON.stringify({ provider, id }), same(model), same(model))
    }
    const group = (provider: string): HTMLOptGroupElement => {
      const group = el('optgroup', '', ...models.filter((model) => model.provider === provider).map(option))
      group.label = provider
      return group
    }
    // The one in use may be gone from Pi's list.
    const missing = current && !models.some(same) ? [option(current)] : []
    this.model.replaceChildren(...missing, ...[...new Set(models.map(({ provider }) => provider))].map(group))
    this.model.hidden = false
    this.used = this.model.value
  }

  private render(): void {
    this.notice.hidden = this.accepted && !this.waiting
    find(this.notice, '.agent-notice-catalogs').hidden = this.waiting !== 'places'
    find(this.notice, '.agent-notice-tags').hidden = this.waiting !== 'tags'
    find(this.notice, '.agent-notice-web').hidden = !isOn(WEB_SEARCH)
    const can = this.ready && this.accepted && !this.busy && !this.switching
    this.model.disabled = !this.ready || this.switching
    find<HTMLButtonElement>(this.form, '.send').hidden = this.busy
    find<HTMLButtonElement>(this.form, '.send').disabled = !can
    find<HTMLButtonElement>(this.form, '.stop').hidden = !this.busy
    const propose = find<HTMLButtonElement>(this.form, '.propose')
    propose.textContent = this.proposes
    propose.hidden = !this.hasFiles
    propose.disabled = !can && this.accepted
    find<HTMLButtonElement>(this.form, '.put').hidden = !this.hasFiles
    find<HTMLButtonElement>(this.form, '.put').disabled = !can && this.accepted
    find<HTMLButtonElement>(this.element, '.new').disabled = !this.ready
    const undo = find<HTMLButtonElement>(this.element, '.undo')
    undo.textContent = this.undoing ? 'Stop undoing' : 'Undo last'
    undo.disabled = !this.undoing && !this.last
    undo.title = this.last ? `Give ${this.last} the old name, tags and place back` : ''
  }

  private async send(message: string): Promise<void> {
    if (!message || !this.ready || !this.accepted || this.busy || this.switching) return
    const { chosen } = this
    this.busy = true
    // Before the answer, which may come first.
    const mine = this.add(el('div', 'agent-message mine', message))
    this.render()
    let sent = false
    await attempt(this.error, async () => {
      await invoke('agent_prompt', { message, keys: chosen })
      sent = true
    })
    if (!sent) {
      mine.remove()
      this.busy = false
      this.render()
      return
    }
    // Others may have been chosen in the meantime.
    if (this.chosen === chosen) this.chosen = null
    if (this.text.value.trim() === message) this.text.value = ''
  }

  private hear(news: News): void {
    switch (news.type) {
      case 'message':
        this.finish()
        break
      case 'text':
        this.message ??= this.add(el('div', 'agent-message'))
        this.message.append(news.text)
        this.follow()
        break
      case 'tool':
        this.finish()
        this.add(el('div', 'note muted', [DOES[news.name] ?? news.name, news.about].filter(Boolean).join(' · ')))
        break
      case 'note':
        this.add(el('div', 'note warn', news.text))
        break
      case 'error':
        this.failure = this.add(el('div', 'agent-message error', news.error || 'The model failed.'))
        break
      case 'retry':
        this.failure?.remove()
        this.failure = this.add(el('div', 'note muted', 'The model failed; trying again…'))
        break
      case 'settled':
        this.busy = false
        this.finish()
        this.render()
        break
      case 'ended':
        this.end()
        this.ended = true
        this.add(el('div', 'agent-message error', ['Pi has ended.', news.error].filter(Boolean).join('\n')))
        this.add(button('', ['Start again'], () => void this.open()))
        this.render()
        break
    }
  }

  /** The message is complete: the addresses in it become links. */
  private finish(): void {
    const { message } = this
    this.message = null
    message?.replaceChildren(...splitLinks(message.textContent).map(({ text, isLink }) => (isLink ? this.link(text) : text)))
  }

  private link(url: string): HTMLElement {
    const link = el('a', '', url)
    link.href = url
    const open = (event: MouseEvent): void => {
      // In the browser, not in this window.
      event.preventDefault()
      void attempt(this.error, () => invoke('open_page', { url }))
    }
    link.addEventListener('click', open)
    // The wheel's button; the right one opens nothing.
    link.addEventListener('auxclick', (event) => event.button === 1 && open(event))
    return link
  }

  /** Adds to the end of the chat. */
  private add<T extends HTMLElement>(element: T): T {
    this.log.append(element)
    this.follow()
    return element
  }

  /** Keeps the end of the chat in sight. */
  private follow(): void {
    this.log.scrollTop = this.log.scrollHeight
  }

  /** Shows the names and tags the agent proposes, with the ticks and the button to apply them. */
  private showNames(preview: Preview, why: Record<string, string>): void {
    this.retire()
    const apply = button('primary', [], () => void this.apply(preview.id, list, summary))
    const does = preview.changes.some(({ tags }) => tags.length) ? 'Change' : 'Rename'
    const list = new ChangeList(() => label())
    const label = (): void => {
      const { length } = list.ticked()
      apply.textContent = `${does} ${files(length)}`
      apply.disabled = !length
    }
    const summary = el('p', 'note muted', preview.unchanged ? `${files(preview.unchanged)} as proposed already.` : '')
    list.show(preview, why)
    label()
    this.retire = () => {
      list.lock()
      apply.remove()
    }
    this.finish()
    this.add(el('div', 'agent-names', list.element, summary, apply))
  }

  private async apply(id: number, list: ChangeList, summary: HTMLElement): Promise<void> {
    const keys = list.ticked()
    // A plan is applied once.
    this.retire()
    // Tags are written into the files, which may take a while on a share.
    const stop = button('', ['Stop'], () => void attempt(this.error, () => invoke('place_stop')))
    summary.after(stop)
    await this.rename(async () => {
      const outcome = await invoke<Outcome>('agent_apply', { id, keys })
      summary.textContent = `${files(outcome.done)} changed.${outcome.notes.length ? ' Not done:' : ''}`
      if (outcome.notes.length) summary.after(notes(outcome))
    })
    stop.remove()
  }

  private async undo(): Promise<void> {
    // Files may have to be copied back, which takes a while.
    this.undoing = true
    this.render()
    await this.rename(async () => {
      const outcome = await invoke<Outcome>('agent_undo')
      this.report(`${files(outcome.done)} as before again.`, outcome)
    })
    this.undoing = false
    this.render()
  }

  /** Says what became of the files the user put into catalogs. */
  private placed(outcome: Outcome | undefined, keep: boolean): void {
    if (outcome) {
      this.report(`${files(outcome.done)} ${keep ? 'copied' : 'moved'} into the catalogs.`, outcome)
      // Those that went are no longer selected; others may have been chosen since.
      if (!keep && outcome.done && !outcome.notes.length && !this.chosen) {
        this.choose('', [])
        this.chosen = null
      }
    }
    this.options.onRenamed()
    void this.load().catch(console.error)
  }

  private report(text: string, outcome: Outcome): void {
    this.add(el('div', 'note muted', `${text}${outcome.notes.length ? ' Not all went well:' : ''}`))
    if (outcome.notes.length) this.add(notes(outcome))
  }

  /** Files are moved from the dialog; from here they are moved back or changed. */
  private showProgress(progress: Progress): void {
    if (!this.places.element.hidden) return this.places.hear(progress)
    this.progress ??= this.add(el('div', 'note muted'))
    // A change of name or tags has no steps.
    this.progress.textContent = progress.percent ? `${progress.name} · ${progress.percent}%` : progress.name
  }

  private async rename(change: () => Promise<void>): Promise<void> {
    await attempt(this.error, change)
    this.progress?.remove()
    this.progress = null
    this.options.onRenamed()
    await this.load().catch(console.error)
  }
}

const notes = ({ notes }: Outcome): HTMLElement => el('ul', 'note warn', ...notes.map((note) => el('li', '', note)))
