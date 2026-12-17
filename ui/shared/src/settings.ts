import { invoke } from '@tauri-apps/api/core'
import { find, removableItem } from './dom'
import type { Action, MediaType, Source } from './types'

const TEMPLATE = `
  <h3 class="sources-title"></h3>
  <ul class="sources"></ul>
  <p>
    <button type="button" class="add-folder primary">Add folder…</button>
    <button type="button" class="rescan">Rescan</button>
  </p>
  <h4>Actions</h4>
  <ul class="actions"></ul>
  <form class="add-action" autocomplete="off">
    <input class="action-name" type="text" placeholder="Name" />
    <input class="action-command" type="text" placeholder="Command (e.g. filebot)" />
    <input class="action-args" type="text" placeholder='Args (e.g. --rename "%f")' />
    <button type="submit">Add</button>
  </form>
`

/** A section's settings: its folders and its custom actions. */
export class SectionSettings {
  private readonly media: MediaType
  private readonly sources: HTMLElement
  private readonly actions: HTMLElement
  private readonly name: HTMLInputElement
  private readonly command: HTMLInputElement
  private readonly args: HTMLInputElement

  constructor(container: HTMLElement, media: MediaType, label: string) {
    container.innerHTML = TEMPLATE
    this.media = media
    this.sources = find(container, '.sources')
    this.actions = find(container, '.actions')
    this.name = find<HTMLInputElement>(container, '.action-name')
    this.command = find<HTMLInputElement>(container, '.action-command')
    this.args = find<HTMLInputElement>(container, '.action-args')
    find(container, '.sources-title').textContent = `${label} folders`
    find(container, '.add-folder').addEventListener('click', () => void this.addFolder())
    find(container, '.rescan').addEventListener('click', () => void this.rescan())
    find(container, '.add-action').addEventListener('submit', (event) => {
      event.preventDefault()
      void this.addAction()
    })
  }

  async refresh(): Promise<void> {
    await this.refreshSources()
    await this.refreshActions()
  }

  async rescan(): Promise<void> {
    await invoke('rescan')
    await this.refreshSources()
  }

  private async refreshSources(): Promise<void> {
    const sources = await sourcesOf(this.media)
    this.sources.replaceChildren(
      ...sources.map(({ id, path, status }) => {
        const unavailable = status.state === 'unavailable'
        const reason = status.reason ? ` (${status.reason})` : ''
        const li = removableItem(unavailable ? `${path} — unavailable${reason}` : path, () => void this.removeSource(id))
        li.className = unavailable ? 'source unavailable' : 'source'
        return li
      }),
    )
  }

  private async refreshActions(): Promise<void> {
    const actions = await invoke<Action[]>('actions', { mediaType: this.media })
    this.actions.replaceChildren(
      ...actions.map(({ id, name, command }) => removableItem(`${name} · ${command}`, () => void this.removeAction(id))),
    )
  }

  private async addFolder(): Promise<void> {
    const path = await invoke<string | null>('pick_folder')
    if (!path) return
    await invoke('add_source', { mediaType: this.media, path })
    await this.refreshSources()
  }

  private async removeSource(id: string): Promise<void> {
    await invoke('remove_source', { id })
    await this.refreshSources()
  }

  private async addAction(): Promise<void> {
    const name = this.name.value.trim()
    const command = this.command.value.trim()
    const args = this.args.value.trim()
    if (!name || !command) return
    await invoke('add_action', { mediaType: this.media, name, command, args })
    this.name.value = ''
    this.command.value = ''
    this.args.value = ''
    await this.refreshActions()
  }

  private async removeAction(id: string): Promise<void> {
    await invoke('remove_action', { id })
    await this.refreshActions()
  }
}

/** The folders of one media type. */
export async function sourcesOf(media: MediaType): Promise<Source[]> {
  const sources = await invoke<Source[]>('sources')
  return sources.filter((source) => source.mediaType === media)
}
