import { attempt, button, card, el } from './shared/dom'
import { isOn, WEB_SEARCH } from './shared/modules'
import { invoke } from '@tauri-apps/api/core'

/** The settings of the module that searches the web for the agent. */
export class WebSearchSettings {
  readonly element = el('section')
  private readonly error = el('p', 'error')
  private readonly list = el('ul', 'cards')

  constructor() {
    this.error.hidden = true
    this.element.append(
      el('h2', '', 'Web search'),
      el(
        'p',
        'muted',
        'When the databases have no answer, the agent searches the web with Tavily and names the page it found. It works without a key, for a few searches; ' +
          'a free key from app.tavily.com allows about a thousand a month. It can be turned off in System, under Modules.',
      ),
      this.error,
      this.list,
    )
  }

  async load(): Promise<void> {
    this.element.hidden = !isOn(WEB_SEARCH)
    if (!this.element.hidden) await this.run(async () => {})
  }

  /** Makes a change, then shows what the settings are. */
  private run(change: () => Promise<unknown>): Promise<void> {
    return attempt(this.error, async () => {
      await change()
      this.list.replaceChildren(this.row(await invoke<boolean>('has_web_search_key')))
    })
  }

  private row(hasKey: boolean): HTMLElement {
    const set = (key: string): Promise<void> => this.run(() => invoke('set_web_search_key', { key }))
    const key = el('input')
    key.type = 'password'
    key.placeholder = hasKey ? 'Key is saved' : 'Key (optional)'
    key.setAttribute('aria-label', 'Key for Tavily')
    const save = button('', ['Save key'], () => {
      if (key.value.trim()) void set(key.value)
    })
    const remove = hasKey ? [button('', ['Remove key'], () => void set(''))] : []
    const row = card('Tavily', el('div', 'note muted', 'https://api.tavily.com'), key, save, ...remove)
    row.classList.add('wraps')
    return row
  }
}
