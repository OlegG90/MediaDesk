import { invoke } from '@tauri-apps/api/core'
import { attempt, el } from './shared/dom'

interface Module {
  id: string
  label: string
  what: string
  on: boolean
  /** Why it can't run on this computer. */
  problem?: string
}

/** The tools, each with a switch; hidden while there are none. */
export class ModuleSettings {
  readonly element = el('div')

  async load(): Promise<void> {
    const modules = await invoke<Module[]>('modules')
    this.element.hidden = !modules.length
    const note = el('p', 'muted', 'A module that is off disappears from the menus.')
    this.element.replaceChildren(el('h2', '', 'Modules'), note, ...modules.map((module) => this.row(module)))
  }

  private row({ id, label, what, on, problem }: Module): HTMLElement {
    const toggle = el('input')
    toggle.type = 'checkbox'
    toggle.checked = on
    const error = el('p', 'error')
    error.hidden = true
    toggle.addEventListener('change', () => {
      void attempt(error, () => invoke('set_module', { id, on: toggle.checked }))
    })
    const text = el('span', 'card-text', label, el('div', 'note muted', what))
    if (problem) text.append(el('div', 'note error', problem))
    return el('div', '', error, el('label', 'card setting', text, toggle))
  }
}
