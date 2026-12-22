import { invoke } from '@tauri-apps/api/core'
import { find } from '../shared/dom'
import { FormDialog } from '../shared/form-dialog'
import type { Source } from '../shared/types'

const FIELDS = `
  <p class="where note muted"></p>
  <label class="field">Name <input class="name" type="text" spellcheck="false" required /></label>
`

/** The dialog that makes a folder in one of the added ones, or gives one another name. */
export class FolderDialog {
  private readonly dialog = new FormDialog({
    title: 'New folder',
    fields: FIELDS,
    submit: ['Create', 'Creating…'],
    run: async () => {
      const [sourceId, name] = [this.sourceId, this.name.value]
      if (this.renaming) await invoke('rename_folder', { sourceId, folder: this.folder, name })
      else await invoke('create_folder', { sourceId, within: this.folder, name })
      return true
    },
  })
  readonly element = this.dialog.element
  private readonly name = this.dialog.input('.name')
  private sourceId = ''
  /** The folder to make one in, or the one to rename; `/`-separated. */
  private folder = ''
  private renaming = false

  /** `place` says in words where the folder will be. */
  show(source: Source, at: string[], place: string): void {
    this.open(source, at, false, '', 'New folder', ['Create', 'Creating…'], place)
  }

  /** Asks for another name for the folder `path`; `place` says in words where it is. */
  rename(source: Source, path: string[], place: string): void {
    this.open(source, path, true, path[path.length - 1], 'Rename folder', ['Rename', 'Renaming…'], place)
  }

  hide(): void {
    this.dialog.hide()
  }

  private open(source: Source, path: string[], renaming: boolean, name: string, title: string, submit: [string, string], place: string): void {
    if (this.dialog.isBusy) return
    this.sourceId = source.id
    this.folder = path.join('/')
    this.renaming = renaming
    this.name.value = name
    this.dialog.title = title
    this.dialog.submitLabels = submit
    find(this.element, '.where').textContent = `In ${place}`
    this.dialog.show(this.name)
    this.name.select()
  }
}
