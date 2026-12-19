import { invoke } from '@tauri-apps/api/core'
import { find } from '../shared/dom'
import { FormDialog } from '../shared/form-dialog'
import { lastPart } from './library'
import { pickInto } from './sources'

const FIELDS = `
  <label class="field">Address
    <span><input class="address" type="text" spellcheck="false" placeholder="\\\\computer\\folder" /><button type="button" class="browse">Browse…</button></span>
  </label>
  <label class="field">Name <input class="name" type="text" /></label>
  <p class="note muted">If the folder needs a name and password, Windows asks for them next and keeps them if you let it. Media Desk never gets them.</p>
`

/** The dialog that adds a network folder to Media. */
export class NetworkDialog {
  private readonly dialog = new FormDialog({
    title: 'Add network folder',
    fields: FIELDS,
    submit: ['Connect', 'Connecting…'],
    run: () => invoke<boolean>('add_network_folder', { address: this.address.value, name: this.name.value }),
  })
  readonly element = this.dialog.element
  private readonly address = this.dialog.input('.address')
  private readonly name = this.dialog.input('.name')

  constructor() {
    this.address.addEventListener('input', () => this.suggestName())
    find(this.element, '.browse').addEventListener('click', () => {
      void this.dialog.attempt(async () => {
        await pickInto(this.address)
        this.suggestName()
      })
    })
  }

  show(): void {
    if (this.dialog.isBusy) return
    this.address.value = this.name.value = ''
    this.suggestName()
    this.dialog.show(this.address)
  }

  hide(): void {
    this.dialog.hide()
  }

  /** An empty name stands for the folder's own. */
  private suggestName(): void {
    this.name.placeholder = lastPart(this.address.value.trim()) || "The folder's own"
  }
}
