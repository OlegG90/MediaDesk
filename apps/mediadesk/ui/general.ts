import { invoke } from '@tauri-apps/api/core'
import { attempt, el } from './shared/dom'

interface Toggles {
  tray: boolean
  autostart: boolean
}

/** How the app starts and closes. */
export class GeneralSettings {
  readonly element = el('div')
  private readonly error = el('p', 'error')
  private readonly tray = this.toggle('Hide to tray on close', 'set_tray')
  private readonly autostart = this.toggle('Launch at startup', 'set_autostart')

  constructor() {
    this.error.hidden = true
    this.element.prepend(this.error)
  }

  /** Reads the settings in use. */
  load(): Promise<void> {
    return attempt(this.error, async () => {
      const toggles = await invoke<Toggles>('get_settings')
      this.tray.checked = toggles.tray
      this.autostart.checked = toggles.autostart
    })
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
