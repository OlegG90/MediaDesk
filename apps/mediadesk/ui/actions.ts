import { invoke } from '@tauri-apps/api/core'
import { attempt, button, card, el, find, kindTags } from './shared/dom'
import { ALL_KINDS, kindsOf } from './shared/kinds'
import type { Action, FileKind } from './shared/types'

const TEMPLATE = `
  <p class="muted">They are in the menu of a file of these kinds, under its other items.</p>
  <p class="error" hidden></p>
  <ul class="actions cards"></ul>
  <form class="action-form" autocomplete="off">
    <label class="field"><span>Name</span><input class="action-name" type="text" /></label>
    <label class="field"><span>Command</span><input class="action-command" type="text" placeholder="e.g. filebot" /></label>
    <label class="field"><span>Arguments</span><input class="action-args" type="text" placeholder='e.g. --rename "%f"' /></label>
    <fieldset class="action-kinds"><legend>For</legend></fieldset>
    <button type="submit" class="primary">Add action</button>
  </form>
`

/** The custom actions in the settings. */
export class ActionSettings {
  readonly element = el('div')
  private readonly actions: HTMLElement
  private readonly error: HTMLElement
  private readonly name: HTMLInputElement
  private readonly command: HTMLInputElement
  private readonly args: HTMLInputElement
  private readonly form: HTMLFormElement
  private readonly kinds: [FileKind, HTMLInputElement][] = []

  constructor() {
    const container = this.element
    container.innerHTML = TEMPLATE
    this.actions = find(container, '.actions')
    this.error = find(container, '.error')
    this.name = find<HTMLInputElement>(container, '.action-name')
    this.command = find<HTMLInputElement>(container, '.action-command')
    this.args = find<HTMLInputElement>(container, '.action-args')
    const kinds = find(container, '.action-kinds')
    for (const [kind, label] of ALL_KINDS) {
      const tick = el('input')
      tick.type = 'checkbox'
      this.kinds.push([kind, tick])
      kinds.append(el('label', '', tick, label))
    }
    kinds.append(el('span', 'note muted', 'None ticked: any file'))
    this.form = find<HTMLFormElement>(container, 'form')
    this.form.addEventListener('submit', (event) => {
      event.preventDefault()
      void this.run(() => this.addAction())
    })
  }

  async load(): Promise<void> {
    const actions = await invoke<Action[]>('actions')
    this.actions.replaceChildren(
      ...actions.map((action) => {
        const { id, name, command, args } = action
        const remove = button('', ['Remove'], () => void this.run(() => this.removeAction(id)))
        return card(name, el('div', 'note mono muted', `${command} ${args}`.trim()), kindTags(kindsOf(action)), remove)
      }),
    )
  }

  private async addAction(): Promise<void> {
    const name = this.name.value.trim()
    const command = this.command.value.trim()
    const args = this.args.value.trim()
    if (!name || !command) return
    const kinds = this.kinds.filter(([, tick]) => tick.checked).map(([kind]) => kind)
    await invoke('add_action', { name, command, args, kinds })
    this.form.reset()
    await this.load()
  }

  private async removeAction(id: string): Promise<void> {
    await invoke('remove_action', { id })
    await this.load()
  }

  private run(change: () => Promise<unknown>): Promise<void> {
    return attempt(this.error, change)
  }
}
