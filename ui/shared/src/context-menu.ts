import { invoke } from '@tauri-apps/api/core'
import type { Action, Entry, MediaType } from './types'

export interface MenuItem {
  label: string
  run: (entry: Entry) => void
}

/** The menu over a file: the section's own items, then its custom actions. */
export class ContextMenu {
  private readonly menu = document.createElement('div')
  private readonly actions = document.createElement('div')
  private readonly media: MediaType
  private entry: Entry | null = null

  constructor(container: HTMLElement, media: MediaType, items: MenuItem[]) {
    this.media = media
    this.menu.className = 'context-menu'
    this.menu.hidden = true
    this.menu.append(...items.map((item) => this.button(item)), this.actions)
    container.append(this.menu)

    document.addEventListener('click', (event) => {
      if (!this.menu.hidden && !this.menu.contains(event.target as Node)) this.hide()
    })
    document.addEventListener('keydown', (event) => {
      if (event.code === 'Escape') this.hide()
    })
  }

  show(entry: Entry, x: number, y: number): void {
    this.entry = entry
    this.menu.style.left = `${x}px`
    this.menu.style.top = `${y}px`
    this.menu.hidden = false
    void this.loadActions()
  }

  hide(): void {
    this.menu.hidden = true
  }

  private async loadActions(): Promise<void> {
    const actions = await invoke<Action[]>('actions', { mediaType: this.media })
    this.actions.replaceChildren(
      ...actions.map(({ id, name }) =>
        this.button({
          label: name,
          run: (entry) => void invoke('run_action', { id, key: entry.key }).catch(console.error),
        }),
      ),
    )
  }

  private button({ label, run }: MenuItem): HTMLButtonElement {
    const button = document.createElement('button')
    button.type = 'button'
    button.textContent = label
    button.addEventListener('click', () => {
      if (this.entry) run(this.entry)
      this.hide()
    })
    return button
  }
}
