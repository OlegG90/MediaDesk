import { attempt, button, card, el, find } from './shared/dom'
import { invoke } from '@tauri-apps/api/core'

type Kind = 'tvmaze' | 'tmdb' | 'omdb' | 'musicbrainz'

interface Source {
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
  <label class="card setting">
    <span class="card-text">Place of the panel</span>
    <select class="dock">
      <option value="right">Right</option>
      <option value="bottom">Bottom</option>
    </select>
  </label>
  <h2>Databases</h2>
  <p class="muted">Titles, episode names and albums are looked up here. Keys are kept in Windows Credential Manager; the model doesn't see them.</p>
  <ul class="sources cards"></ul>
  <form class="inline-form" autocomplete="off">
    <input class="name" type="text" placeholder="Name" aria-label="Name" />
    <select class="kind" aria-label="Kind"></select>
    <input class="url" type="text" placeholder="Address (optional)" aria-label="Address" />
    <button type="submit">Add database</button>
  </form>
`

/** The agent's part of the app's settings: the place of its panel and the databases it may search. */
export class AgentSettings {
  readonly element = el('div')
  private readonly error: HTMLElement
  private readonly dock: HTMLSelectElement
  private readonly list: HTMLElement

  /** `onDock` runs when the panel gets another place. */
  constructor(onDock: () => void) {
    this.element.innerHTML = TEMPLATE
    this.error = find(this.element, '.error')
    this.dock = find<HTMLSelectElement>(this.element, '.dock')
    this.list = find(this.element, '.sources')
    const name = find<HTMLInputElement>(this.element, '.name')
    const kind = find<HTMLSelectElement>(this.element, '.kind')
    const url = find<HTMLInputElement>(this.element, '.url')
    kind.append(...Object.entries(KINDS).map(([value, label]) => new Option(label, value)))
    this.dock.addEventListener('change', () => {
      void this.run(async () => {
        await invoke('set_agent_dock', { dock: this.dock.value })
        onDock()
      })
    })
    find(this.element, 'form').addEventListener('submit', (event) => {
      event.preventDefault()
      void this.run(async () => {
        await invoke('add_lookup_source', { name: name.value, kind: kind.value, url: url.value })
        name.value = url.value = ''
      })
    })
  }

  /** Reads the settings in use. */
  load(): Promise<void> {
    return this.run(async () => {})
  }

  /** Makes a change, then shows what the settings are. */
  private run(change: () => Promise<unknown>): Promise<void> {
    return attempt(this.error, async () => {
      await change()
      this.dock.value = (await invoke<{ dock: string }>('agent_settings')).dock
      this.list.replaceChildren(...(await invoke<Source[]>('lookup_sources')).map((source) => this.row(source)))
    })
  }

  private row({ name, kind, url, needsKey, hasKey }: Source): HTMLElement {
    const remove = button('', ['Remove'], () => void this.run(() => invoke('remove_lookup_source', { name })))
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
