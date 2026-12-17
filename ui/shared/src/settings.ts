import { invoke } from '@tauri-apps/api/core'
import { attempt, button, card, el, find } from './dom'
import type { Action, MediaType } from './types'

const TEMPLATE = `
  <p class="error" hidden></p>
  <h2>Actions in the file menu</h2>
  <ul class="actions cards"></ul>
  <form class="inline-form" autocomplete="off">
    <input class="action-name" type="text" placeholder="Name" aria-label="Name" />
    <input class="action-command" type="text" placeholder="Command (e.g. filebot)" aria-label="Command" />
    <input class="action-args" type="text" placeholder='Args (e.g. --rename "%f")' aria-label="Arguments" />
    <button type="submit">Add action</button>
  </form>
`

/** A section's settings: its custom actions. */
export class SectionSettings {
  private readonly media: MediaType
  private readonly actions: HTMLElement
  private readonly error: HTMLElement
  private readonly name: HTMLInputElement
  private readonly command: HTMLInputElement
  private readonly args: HTMLInputElement

  constructor(container: HTMLElement, media: MediaType) {
    container.innerHTML = TEMPLATE
    this.media = media
    this.actions = find(container, '.actions')
    this.error = find(container, '.error')
    this.name = find<HTMLInputElement>(container, '.action-name')
    this.command = find<HTMLInputElement>(container, '.action-command')
    this.args = find<HTMLInputElement>(container, '.action-args')
    find(container, 'form').addEventListener('submit', (event) => {
      event.preventDefault()
      void this.run(() => this.addAction())
    })
  }

  async refreshActions(): Promise<void> {
    const actions = await invoke<Action[]>('actions', { mediaType: this.media })
    this.actions.replaceChildren(
      ...actions.map(({ id, name, command, args }) => {
        const remove = button('', ['Remove'], () => void this.run(() => this.removeAction(id)))
        return card(name, el('div', 'note mono muted', `${command} ${args}`.trim()), remove)
      }),
    )
  }

  private async addAction(): Promise<void> {
    const name = this.name.value.trim()
    const command = this.command.value.trim()
    const args = this.args.value.trim()
    if (!name || !command) return
    await invoke('add_action', { mediaType: this.media, name, command, args })
    for (const input of [this.name, this.command, this.args]) input.value = ''
    await this.refreshActions()
  }

  private async removeAction(id: string): Promise<void> {
    await invoke('remove_action', { mediaType: this.media, id })
    await this.refreshActions()
  }

  private run(change: () => Promise<unknown>): Promise<void> {
    return attempt(this.error, change)
  }
}
