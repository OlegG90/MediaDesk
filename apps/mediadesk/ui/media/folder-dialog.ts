import { invoke } from '@tauri-apps/api/core'
import { find } from '../shared/dom'
import { FormDialog } from '../shared/form-dialog'
import type { Source } from '../shared/types'

const FIELDS = `
  <p class="where note muted"></p>
  <label class="field">Name <input class="name" type="text" spellcheck="false" required /></label>
`

/** The dialog that makes a folder in one of the added ones. */
export class FolderDialog {
  private readonly dialog = new FormDialog({
    title: 'New folder',
    fields: FIELDS,
    submit: ['Create', 'Creating…'],
    run: async () => {
      await invoke('create_folder', { sourceId: this.sourceId, within: this.within, name: this.name.value })
      return true
    },
  })
  readonly element = this.dialog.element
  private readonly name = this.dialog.input('.name')
  private sourceId = ''
  private within = ''

  /** `place` says in words where the folder will be. */
  show(source: Source, at: string[], place: string): void {
    if (this.dialog.isBusy) return
    this.sourceId = source.id
    this.within = at.join('/')
    this.name.value = ''
    find(this.element, '.where').textContent = `In ${place}`
    this.dialog.show(this.name)
  }

  hide(): void {
    this.dialog.hide()
  }
}
