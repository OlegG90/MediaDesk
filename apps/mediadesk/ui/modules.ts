import { attempt, el, kindTags } from './shared/dom'
import { loadModules, setModule, type Module } from './shared/modules'

/** The modules, each with a switch. */
export class ModuleSettings {
  readonly element = el('div')

  async load(): Promise<void> {
    const { files, agent, catalogs } = await loadModules()
    const rows = (modules: Module[]): HTMLElement[] => modules.map((module) => this.row(module))
    this.element.replaceChildren(
      el('p', 'muted', 'A module that is off disappears from the menus. One that is on is there only for the kinds of files it is for.'),
      el('h2', '', 'Work on files'),
      ...rows(files),
      el('h2', '', 'Agent'),
      ...rows(agent),
      el('h2', '', 'Catalogs'),
      el('p', 'muted', 'The agent doesn’t see the libraries of one that is off. Its address and key are kept for when it is on again.'),
      ...rows(catalogs),
    )
  }

  private row({ id, label, what, takes, on, problem }: Module): HTMLElement {
    const toggle = el('input')
    toggle.type = 'checkbox'
    toggle.checked = on
    const error = el('p', 'error')
    error.hidden = true
    toggle.addEventListener('change', () => {
      void attempt(error, () => setModule(id, toggle.checked))
    })
    const text = el('span', 'card-text', label, el('div', 'note muted', what))
    if (problem) text.append(el('div', 'note error', problem))
    return el('div', '', error, el('label', 'card setting', text, ...(takes.length ? [kindTags(takes)] : []), toggle))
  }
}
