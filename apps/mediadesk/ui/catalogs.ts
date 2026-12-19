import { invoke } from '@tauri-apps/api/core'
import { isOffline, lastPart } from './media/library'
import { attempt, button, el, find, redraw, whenReleased } from './shared/dom'
import { formatSize } from './shared/format'
import { icon } from './shared/icons'
import type { Source } from './shared/types'

const DIALOG = `
  <h2>Add network folder</h2>
  <form autocomplete="off">
    <label class="field">Address
      <span><input class="address" type="text" spellcheck="false" placeholder="\\\\computer\\folder" /><button type="button" class="browse">Browse…</button></span>
    </label>
    <label class="field">Name <input class="name" type="text" placeholder="The folder's own" /></label>
    <label class="tick"><input class="shown" type="checkbox" /> Show in Media</label>
    <p class="note muted">If the folder needs a name and password, Windows asks for them next.</p>
    <p class="error" hidden></p>
    <p class="dialog-buttons">
      <button type="submit" class="connect primary">Connect</button>
      <button type="button" class="cancel">Cancel</button>
    </p>
  </form>
`

/** The page with the network folders: whether each can be reached, and whether Media shows it. */
export class Catalogs {
  readonly element = el('section', 'page')
  private readonly error = el('p', 'error')
  private readonly rows = el('ul', 'cards')
  private readonly empty = el('p', 'muted', 'No network folders yet.')
  private readonly dialog = new AddDialog()
  private folders: Source[] = []
  private names = new Map<string, string>()
  /** The folders and names as last given. */
  private given = ''
  /** The room left in each folder, in bytes, as last heard, by its path. */
  private readonly space = new Map<string, number>()
  /** The folders being signed in to, shown or hidden: their controls wait. */
  private readonly busy = new Set<string>()

  constructor() {
    this.element.hidden = this.error.hidden = true
    const add = button('primary', ['Add network folder…'], () => this.dialog.show())
    this.element.append(
      el('div', 'page-head', el('h1', '', 'Catalogs'), add),
      el('p', 'muted', "Network folders where media files are kept. One that isn't shown in Media can still be copied to."),
      this.error,
      this.rows,
      this.empty,
      el(
        'p',
        'note muted',
        "Sign in opens Windows' own window. Windows keeps the password if you let it; Media Desk never gets it. Remove takes the folder off this list, its files stay.",
      ),
      this.dialog.element,
    )
  }

  show(): void {
    this.element.hidden = false
    this.error.hidden = true
    void this.render()
    this.measure()
  }

  hide(): void {
    this.element.hidden = true
    this.dialog.hide()
  }

  /** Takes the added folders, of which the network ones are shown. */
  update(sources: Source[], names: Map<string, string>): void {
    const folders = sources.filter(({ network }) => network)
    const given = JSON.stringify([folders, [...names]])
    // Only their files changed.
    if (given === this.given) return
    this.given = given
    this.folders = folders
    this.names = names
    void this.render()
    if (!this.element.hidden) this.measure()
  }

  /** Asks how much room there is in the folders within reach. */
  private measure(): void {
    for (const { id, path, status } of this.folders) {
      if (status.state !== 'available') continue
      invoke<number | null>('free_space', { id }).then((free) => {
        if (free === null) this.space.delete(path)
        else this.space.set(path, free)
        void this.render()
      }, console.error)
    }
  }

  private async render(): Promise<void> {
    await whenReleased()
    redraw(this.rows, this.folders.map((folder) => this.row(folder)), (element) => element.dataset.id)
    this.empty.hidden = this.folders.length > 0
  }

  private row(folder: Source): HTMLElement {
    const { id, path, status, hidden } = folder
    const name = this.names.get(id) ?? path
    const tick = el('input')
    tick.type = 'checkbox'
    tick.checked = !hidden
    tick.dataset.id = `show ${id}`
    tick.addEventListener('change', () => void this.setHidden(folder, !tick.checked))
    const signIn = button('primary', ['Sign in…'], () => void this.change(id, () => invoke('sign_in', { id })))
    signIn.dataset.id = `sign in ${id}`
    const remove = button('', ['Remove'], () => void this.change(id, () => invoke('remove_source', { id })))
    remove.dataset.id = `remove ${id}`
    remove.setAttribute('aria-label', `Remove ${name} from the list`)
    for (const control of [tick, signIn, remove]) control.disabled = this.busy.has(id)
    const text = el(
      'div',
      'card-text',
      el('div', 'source-name', name),
      el('div', 'note muted', path),
      el('div', `note ${isOffline(folder) ? 'warn' : 'muted'}`, this.stateOf(folder)),
      el('label', 'tick', tick, ' Show in Media'),
    )
    return el('li', 'card catalog', icon('network'), text, ...(status.signIn ? [signIn] : []), remove)
  }

  private stateOf({ path, status }: Source): string {
    if (status.signIn) return 'Needs a name and password'
    if (status.state === 'unavailable') return `Offline: ${status.reason ?? 'it does not answer'}`
    if (status.state === 'unknown') return 'Looking…'
    const free = this.space.get(path)
    return free === undefined ? 'Available' : `Available · ${formatSize(free)} free`
  }

  private setHidden(folder: Source, hidden: boolean): Promise<void> {
    const before = folder.hidden
    // The tick stays as it was set until the folders are read again.
    folder.hidden = hidden
    return this.change(folder.id, async () => {
      try {
        await invoke('set_hidden', { id: folder.id, hidden })
      } catch (error) {
        folder.hidden = before
        throw error
      }
    })
  }

  /** Runs a change of one folder, whose controls wait for it. */
  private async change(id: string, run: () => Promise<unknown>): Promise<void> {
    const { activeElement } = document
    const control = activeElement instanceof HTMLElement ? activeElement.dataset.id : undefined
    this.busy.add(id)
    await this.render()
    await attempt(this.error, run)
    this.busy.delete(id)
    await this.render()
    // A control that is off loses the focus.
    if (!control || document.activeElement !== document.body) return
    const again = [...this.rows.querySelectorAll<HTMLElement>('[data-id]')].find(({ dataset }) => dataset.id === control)
    again?.focus({ preventScroll: true })
  }
}

/** The dialog that adds a network folder. */
class AddDialog {
  readonly element = el('section', 'dialog')
  private readonly address: HTMLInputElement
  private readonly name: HTMLInputElement
  private readonly shown: HTMLInputElement
  private readonly error: HTMLElement
  private readonly controls: (HTMLInputElement | HTMLButtonElement)[]
  /** The folder is being connected: the dialog stays until it can say how that went. */
  private connecting = false

  constructor() {
    this.element.hidden = true
    this.element.setAttribute('role', 'dialog')
    this.element.setAttribute('aria-label', 'Add network folder')
    this.element.innerHTML = DIALOG
    this.address = find<HTMLInputElement>(this.element, '.address')
    this.name = find<HTMLInputElement>(this.element, '.name')
    this.shown = find<HTMLInputElement>(this.element, '.shown')
    this.error = find(this.element, '.error')
    this.controls = [...this.element.querySelectorAll<HTMLInputElement | HTMLButtonElement>('input, button')]
    this.address.addEventListener('input', () => this.suggestName())
    find(this.element, '.browse').addEventListener('click', () => void this.browse())
    find(this.element, '.cancel').addEventListener('click', () => this.hide())
    this.element.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') this.hide()
    })
    find(this.element, 'form').addEventListener('submit', (event) => {
      event.preventDefault()
      void this.connect()
    })
  }

  show(): void {
    if (this.connecting) return
    this.address.value = this.name.value = ''
    this.shown.checked = true
    this.error.hidden = true
    this.suggestName()
    this.element.hidden = false
    this.address.focus()
  }

  hide(): void {
    if (!this.connecting) this.element.hidden = true
  }

  /** An empty name stands for the folder's own. */
  private suggestName(): void {
    this.name.placeholder = lastPart(this.address.value.trim()) || "The folder's own"
  }

  private browse(): Promise<void> {
    return attempt(this.error, async () => {
      const path = await invoke<string | null>('pick_folder')
      if (!path) return
      this.address.value = path
      this.suggestName()
    })
  }

  private async connect(): Promise<void> {
    this.setConnecting(true)
    let added = false
    await attempt(this.error, async () => {
      const [address, name, hidden] = [this.address.value, this.name.value, !this.shown.checked]
      added = await invoke<boolean>('add_network_folder', { address, name, hidden })
    })
    this.setConnecting(false)
    // Without the sign-in it stays, to try again.
    if (added) this.hide()
    else this.address.focus()
  }

  private setConnecting(connecting: boolean): void {
    this.connecting = connecting
    for (const control of this.controls) control.disabled = connecting
    find(this.element, '.connect').textContent = connecting ? 'Connecting…' : 'Connect'
  }
}
