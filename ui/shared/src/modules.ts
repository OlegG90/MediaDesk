import { invoke } from '@tauri-apps/api/core'
import { attempt, el } from './dom'
import type { MediaType } from './types'

interface Module {
  id: string
  label: string
  what: string
  on: boolean
  /** Why it can't run on this computer. */
  problem?: string
}

/** The sections' tools, each with a switch; hidden while there are none. */
export class ModuleSettings {
  readonly element = el('div')
  private readonly media: MediaType[]

  constructor(...media: MediaType[]) {
    this.media = media
  }

  async load(): Promise<void> {
    // A section another app has open can't be asked.
    const lists = await Promise.all(
      this.media.map(async (media) => {
        const modules = await invoke<Module[]>('modules', { mediaType: media }).catch((): Module[] => [])
        return modules.map((module) => this.row(media, module))
      }),
    )
    const rows = lists.flat()
    this.element.hidden = !rows.length
    const note = el('p', 'muted', 'A module that is off disappears from the menus.')
    this.element.replaceChildren(el('h2', '', 'Modules'), note, ...rows)
  }

  private row(mediaType: MediaType, { id, label, what, on, problem }: Module): HTMLElement {
    const toggle = el('input')
    toggle.type = 'checkbox'
    toggle.checked = on
    const error = el('p', 'error')
    error.hidden = true
    toggle.addEventListener('change', () => {
      void attempt(error, () => invoke('set_module', { mediaType, id, on: toggle.checked }))
    })
    const text = el('span', 'card-text', label, el('div', 'note muted', what))
    if (problem) text.append(el('div', 'note error', problem))
    return el('div', '', error, el('label', 'card setting', text, toggle))
  }
}
