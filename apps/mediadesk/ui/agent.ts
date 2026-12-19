import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { ChangeList, files } from './shared/changes'
import { attempt, button, el, find } from './shared/dom'
import type { Entry, Outcome, Preview } from './shared/types'

const TEMPLATE = `
  <header class="agent-head">
    <h2>Agent</h2>
    <select class="model" aria-label="Model" hidden></select>
    <button type="button" class="new quiet">New chat</button>
    <button type="button" class="undo quiet" title="Give the files of the last apply their old names back">Undo last</button>
    <button type="button" class="close quiet">Close</button>
  </header>
  <p class="error" hidden></p>
  <div class="agent-notice" hidden>
    <p>The names of the files you select, with their folders inside the added ones, go to the provider of the model
      chosen above. Titles go to the databases in the settings. The files themselves stay here.</p>
    <button type="button" class="accept primary">I understand</button>
  </div>
  <div class="agent-log" role="log"></div>
  <form class="agent-form" autocomplete="off">
    <p class="agent-about">
      <span class="about"></span>
      <button type="button" class="propose">Propose names</button>
    </p>
    <textarea rows="2" aria-label="Message to the agent" placeholder="Ask about the files, or say how to name them"></textarea>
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
  dock: 'right' | 'bottom'
  accepted: boolean
  canUndo: boolean
}

type News =
  | { type: 'message' | 'retry' | 'settled' }
  | { type: 'text'; text: string }
  | { type: 'tool'; name: string; about: string }
  | { type: 'error' | 'ended'; error: string }

/** What the agent does while it uses a tool. */
const DOES: Record<string, string> = {
  mediadesk_selection: 'Looks at the selected files',
  mediadesk_lookup: 'Searches',
  mediadesk_propose: 'Proposes names',
}

/** The agent's panel: a chat with Pi about the files chosen in Media, and the names it proposes. */
export class AgentPanel {
  readonly element = el('aside', 'agent')
  private readonly error: HTMLElement
  private readonly notice: HTMLElement
  private readonly log: HTMLElement
  private readonly form: HTMLFormElement
  private readonly about: HTMLElement
  private readonly text: HTMLTextAreaElement
  private readonly model: HTMLSelectElement
  private readonly onRenamed: () => void
  /** The files chosen since the last message; `null` when they are the same. */
  private chosen: string[] | null = null
  private hasFiles = false
  /** Counts the openings and closings, so that a late answer to an earlier one is dropped. */
  private turn = 0
  /** The model Pi uses, as the picker's value. */
  private used = ''
  /** Pi runs and can be asked. */
  private ready = false
  private busy = false
  /** Pi is being given another model: nothing is sent until it is clear which one serves. */
  private switching = false
  private accepted = false
  private canUndo = false
  /** The message being written. */
  private message: HTMLElement | null = null
  /** The last error shown: Pi may still try again. */
  private failure: HTMLElement | null = null
  /** Lets go of the names shown: others took their place. */
  private retire: () => void = () => {}

  /** `onRenamed` runs when files may have other names. */
  constructor(onRenamed: () => void) {
    this.onRenamed = onRenamed
    this.element.hidden = true
    this.element.setAttribute('aria-label', 'Agent')
    this.element.innerHTML = TEMPLATE
    this.error = find(this.element, '.error')
    this.notice = find(this.element, '.agent-notice')
    this.log = find(this.element, '.agent-log')
    this.form = find<HTMLFormElement>(this.element, 'form')
    this.about = find(this.element, '.about')
    this.text = find<HTMLTextAreaElement>(this.element, 'textarea')
    this.model = find<HTMLSelectElement>(this.element, '.model')
    this.onClick('.close', () => this.close())
    this.onClick('.new', () => this.startAnew())
    this.onClick('.undo', () => this.undo())
    this.onClick('.accept', () => this.accept())
    this.onClick('.propose', () => this.send('Propose names for the selected files.'))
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
    this.choose('', [])
    this.chosen = null
  }

  /** Puts the panel where the settings say. */
  async place(): Promise<void> {
    const { dock, accepted, canUndo } = await invoke<Settings>('agent_settings')
    this.element.parentElement?.classList.toggle('agent-below', dock === 'bottom')
    this.accepted = accepted
    this.canUndo = canUndo
    this.render()
  }

  toggle(): void {
    void (this.element.hidden ? this.open() : this.close())
  }

  /** Opens the panel for these files; `what` says which they are. */
  ask(what: string, entries: Entry[]): void {
    void this.open().then(() => {
      if (!this.ready) return
      if (entries.length > MOST_FILES) {
        this.error.textContent = `${what} has ${files(entries.length)}: the most at once is ${MOST_FILES}. Choose a folder inside it.`
        this.error.hidden = false
        return
      }
      this.choose(what, entries)
    })
  }

  private onClick(selector: string, run: () => unknown): void {
    find(this.element, selector).addEventListener('click', () => void run())
  }

  private choose(what: string, entries: Entry[]): void {
    this.chosen = entries.map(({ key }) => key)
    this.hasFiles = entries.length > 0
    this.about.textContent = this.hasFiles
      ? `About ${what}${entries.length > 1 ? `: ${files(entries.length)}` : ''}`
      : 'Choose files with “Ask the agent…” in the menu of a video or a folder in Media.'
    this.render()
    if (this.hasFiles) this.text.focus()
  }

  /** Starts Pi if the panel is open without it, such as when it wasn't found. */
  retry(): void {
    if (!this.element.hidden) void this.open()
  }

  private async open(): Promise<void> {
    this.element.hidden = false
    if (this.ready) return
    const turn = ++this.turn
    this.empty()
    await attempt(this.error, async () => {
      await this.place()
      if (turn !== this.turn) return
      const { installed, models, model } = await invoke<Opened>('agent_open')
      if (turn !== this.turn) return
      if (!installed) throw `Pi Coding Agent wasn't found. Choose it in System, under Programs, or install it and choose a model in it first: ${INSTALL}`
      this.showModels(models, model)
      this.ready = true
    })
    this.render()
  }

  private async close(): Promise<void> {
    this.element.hidden = true
    this.end()
    await attempt(this.error, () => invoke('agent_close'))
  }

  /** Pi is gone, and the chat with it. */
  private end(): void {
    this.turn++
    this.ready = false
    this.busy = false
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
    return attempt(this.error, async () => {
      await invoke('agent_new')
      this.empty()
    })
  }

  private async accept(): Promise<void> {
    await attempt(this.error, async () => {
      await invoke('accept_agent')
      this.accepted = true
    })
    this.render()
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
    this.notice.hidden = this.accepted
    const can = this.ready && this.accepted && !this.busy && !this.switching
    this.model.disabled = !this.ready || this.switching
    find<HTMLButtonElement>(this.form, '.send').hidden = this.busy
    find<HTMLButtonElement>(this.form, '.send').disabled = !can
    find<HTMLButtonElement>(this.form, '.stop').hidden = !this.busy
    find<HTMLButtonElement>(this.form, '.propose').hidden = !this.hasFiles
    find<HTMLButtonElement>(this.form, '.propose').disabled = !can
    find<HTMLButtonElement>(this.element, '.new').disabled = !this.ready
    find<HTMLButtonElement>(this.element, '.undo').disabled = !this.canUndo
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
        this.message = null
        break
      case 'text':
        this.message ??= this.add(el('div', 'agent-message'))
        this.message.append(news.text)
        this.follow()
        break
      case 'tool':
        this.message = null
        this.add(el('div', 'note muted', [DOES[news.name] ?? news.name, news.about].filter(Boolean).join(' · ')))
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
        this.message = null
        this.render()
        break
      case 'ended':
        this.end()
        this.add(el('div', 'agent-message error', ['Pi has ended.', news.error].filter(Boolean).join('\n')))
        this.add(button('', ['Start again'], () => void this.open()))
        this.render()
        break
    }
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

  /** Shows the names the agent proposes, with the ticks and the button to apply them. */
  private showNames(preview: Preview, why: Record<string, string>): void {
    this.retire()
    const apply = button('primary', [], () => void this.apply(preview.id, list, apply, summary))
    const list = new ChangeList(() => label())
    const label = (): void => {
      const { length } = list.ticked()
      apply.textContent = `Rename ${files(length)}`
      apply.disabled = !length
    }
    const summary = el('p', 'note muted', preview.unchanged ? `${files(preview.unchanged)} named so already.` : '')
    list.show(preview, why)
    label()
    this.retire = () => {
      list.lock()
      apply.remove()
    }
    this.message = null
    this.add(el('div', 'agent-names', list.element, summary, apply))
  }

  private async apply(id: number, list: ChangeList, apply: HTMLElement, summary: HTMLElement): Promise<void> {
    const keys = list.ticked()
    // A plan is applied once.
    this.retire()
    await this.rename(async () => {
      const outcome = await invoke<Outcome>('agent_apply', { id, keys })
      summary.textContent = `${files(outcome.done)} renamed.${outcome.notes.length ? ' Not done:' : ''}`
      if (outcome.notes.length) summary.after(notes(outcome))
    })
    apply.remove()
  }

  private undo(): Promise<void> {
    return this.rename(async () => {
      const outcome = await invoke<Outcome>('agent_undo')
      this.add(el('div', 'note muted', `${files(outcome.done)} got the old names back.${outcome.notes.length ? ' Not done:' : ''}`))
      if (outcome.notes.length) this.add(notes(outcome))
    })
  }

  private async rename(change: () => Promise<void>): Promise<void> {
    await attempt(this.error, change)
    this.onRenamed()
    await this.place().catch(console.error)
  }
}

const notes = ({ notes }: Outcome): HTMLElement => el('ul', 'note warn', ...notes.map((note) => el('li', '', note)))
