import { invoke } from '@tauri-apps/api/core'
import { attempt, el } from './shared/dom'

/** The colours chosen for the window; null follows Windows. */
type Theme = 'light' | 'dark' | null

interface Settings {
  theme: Theme
  tray: boolean
  autostart: boolean
}

const THEMES: [Theme, string][] = [
  [null, 'Same as Windows'],
  ['light', 'Light'],
  ['dark', 'Dark'],
]

/** How the app looks, starts and closes. */
export class GeneralSettings {
  readonly element = el('div')
  private readonly error = el('p', 'error')
  /** The theme in use, to go back to. */
  private themeInUse = 0
  private readonly theme = this.themes()
  private readonly tray = this.toggle('Hide to tray on close', 'set_tray')
  private readonly autostart = this.toggle('Launch at startup', 'set_autostart')

  constructor() {
    this.error.hidden = true
    this.element.prepend(this.error)
  }

  /** Reads the settings in use. */
  load(): Promise<void> {
    return attempt(this.error, async () => {
      const settings = await invoke<Settings>('get_settings')
      this.theme.selectedIndex = this.themeInUse = THEMES.findIndex(([theme]) => theme === settings.theme)
      this.tray.checked = settings.tray
      this.autostart.checked = settings.autostart
    })
  }

  /** Adds the choice of colours; one that fails goes back. */
  private themes(): HTMLSelectElement {
    const select = el('select')
    select.append(...THEMES.map(([, label]) => new Option(label)))
    select.addEventListener('change', () => {
      const [theme] = THEMES[select.selectedIndex]
      void attempt(this.error, () => invoke('set_theme', { theme })).then(() => {
        if (this.error.hidden) this.themeInUse = select.selectedIndex
        else select.selectedIndex = this.themeInUse
      })
    })
    this.element.append(el('label', 'card setting', el('span', 'card-text', 'Theme'), select))
    return select
  }

  /** Adds a switch that runs `command`; one that fails goes back. */
  private toggle(label: string, command: string): HTMLInputElement {
    const input = el('input')
    input.type = 'checkbox'
    input.addEventListener('change', () => {
      const enabled = input.checked
      void attempt(this.error, () => invoke(command, { enabled })).then(() => {
        if (!this.error.hidden) input.checked = !enabled
      })
    })
    this.element.append(el('label', 'card setting', el('span', 'card-text', label), input))
    return input
  }
}
