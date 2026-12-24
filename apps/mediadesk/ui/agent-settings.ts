import { attempt, button, card, el, find } from './shared/dom'
import { WebSearchSettings } from './web-search'
import { invoke } from '@tauri-apps/api/core'

type Kind = 'tvmaze' | 'tmdb' | 'omdb' | 'musicbrainz'

interface Database {
  name: string
  kind: Kind
  url: string
  needsKey: boolean
  hasKey: boolean
}

const KINDS: Record<Kind, string> = { tvmaze: 'TVmaze', tmdb: 'TMDb', omdb: 'OMDb', musicbrainz: 'MusicBrainz' }

const TEMPLATE = `
  <p class="muted">The agent runs on Pi Coding Agent; models and their keys are set up in Pi. The names of the files you
    select, with their folders inside the added ones, go to the provider of the chosen model, and the tags of music once
    you agree to that.</p>
  <p class="error" hidden></p>
  <h2>Databases</h2>
  <p class="muted">Titles, episode names and albums are looked up here. Keys are kept in Windows Credential Manager; the model doesn't see them.</p>
  <ul class="databases cards"></ul>
  <form class="inline-form" autocomplete="off">
    <input class="name" type="text" placeholder="Name" aria-label="Name" />
    <select class="kind" aria-label="Kind"></select>
    <input class="url" type="text" placeholder="Address (optional)" aria-label="Address" />
    <button type="submit">Add database</button>
  </form>
`

/** The agent's part of the app's settings: the databases it may search, and the web. */
export class AgentSettings {
  readonly element = el('div')
  private readonly error: HTMLElement
  private readonly list: HTMLElement
  private readonly web = new WebSearchSettings()

  constructor() {
    this.element.innerHTML = TEMPLATE
    this.element.append(this.web.element)
    this.error = find(this.element, '.error')
    this.list = find(this.element, '.databases')
    const name = find<HTMLInputElement>(this.element, '.name')
    const kind = find<HTMLSelectElement>(this.element, '.kind')
    const url = find<HTMLInputElement>(this.element, '.url')
    kind.append(...Object.entries(KINDS).map(([value, label]) => new Option(label, value)))
    find(this.element, 'form').addEventListener('submit', (event) => {
      event.preventDefault()
      void this.run(async () => {
        await invoke('add_lookup_database', { name: name.value, kind: kind.value, url: url.value })
        name.value = url.value = ''
      })
    })
  }

  /** Reads the settings in use. */
  async load(): Promise<void> {
    await Promise.all([this.run(async () => {}), this.web.load()])
  }

  /** Makes a change, then shows what the settings are. */
  private run(change: () => Promise<unknown>): Promise<void> {
    return attempt(this.error, async () => {
      await change()
      this.list.replaceChildren(...(await invoke<Database[]>('lookup_databases')).map((database) => this.row(database)))
    })
  }

  private row({ name, kind, url, needsKey, hasKey }: Database): HTMLElement {
    const remove = button('', ['Remove'], () => void this.run(() => invoke('remove_lookup_database', { name })))
    const note = el('div', 'note muted', `${KINDS[kind]} · ${url}`)
    if (!needsKey) return card(name, note, remove)
    // Beside the panel there is little room: the key goes below.
    const key = el('input')
    key.type = 'password'
    key.placeholder = hasKey ? 'Key is saved' : 'Key needed'
    key.setAttribute('aria-label', `Key for ${name}`)
    const save = button('', ['Save key'], () => {
      // An empty one would remove the key; that goes with the database.
      if (key.value.trim()) void this.run(() => invoke('set_lookup_key', { name, key: key.value }))
    })
    const row = card(name, note, key, save, remove)
    row.classList.add('wraps')
    return row
  }
}
