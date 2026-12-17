import { find } from './dom'
import { buildTree, sortEntries, type SortBy, type TreeNode } from './tree'
import type { Entry, Source } from './types'

type ViewMode = 'flat' | 'tree'

/** How the file list is shown. Sections given the same state stay in step. */
export interface ListState {
  mode: ViewMode
  sortBy: SortBy
  ascending: boolean
  search: string
}

export const newListState = (): ListState => ({ mode: 'flat', sortBy: 'name', ascending: true, search: '' })

const TEMPLATE = `
  <div class="toolbar">
    <div class="seg mode-seg">
      <button type="button" data-value="flat">List</button>
      <button type="button" data-value="tree">Folders</button>
    </div>
    <div class="seg sort-seg">
      <button type="button" data-value="name">Name</button>
      <button type="button" data-value="date">Date</button>
    </div>
    <button type="button" class="sort-dir" title="Sort direction"></button>
    <input class="search" type="search" placeholder="Search" />
  </div>
  <ul class="entries"></ul>
`

interface ListOptions {
  state: ListState
  onSelect: (entry: Entry) => void
  onContextMenu: (entry: Entry, x: number, y: number) => void
}

/** The file list with its toolbar, as a flat list or as folders. */
export class FileList {
  private entries: Entry[] = []
  private sources: Source[] = []
  private readonly state: ListState
  private readonly onSelect: (entry: Entry) => void
  private readonly list: HTMLElement
  private readonly modeButtons: NodeListOf<HTMLButtonElement>
  private readonly sortButtons: NodeListOf<HTMLButtonElement>
  private readonly sortDir: HTMLElement
  private readonly search: HTMLInputElement

  constructor(container: HTMLElement, { state, onSelect, onContextMenu }: ListOptions) {
    container.innerHTML = TEMPLATE
    this.state = state
    this.onSelect = onSelect
    this.list = find(container, '.entries')
    this.modeButtons = container.querySelectorAll<HTMLButtonElement>('.mode-seg button')
    this.sortButtons = container.querySelectorAll<HTMLButtonElement>('.sort-seg button')
    this.sortDir = find(container, '.sort-dir')
    this.search = find<HTMLInputElement>(container, '.search')

    for (const button of this.modeButtons) {
      button.addEventListener('click', () => this.change({ mode: button.dataset.value as ViewMode }))
    }
    for (const button of this.sortButtons) {
      button.addEventListener('click', () => this.change({ sortBy: button.dataset.value as SortBy }))
    }
    this.sortDir.addEventListener('click', () => this.change({ ascending: !state.ascending }))
    this.search.addEventListener('input', () => this.change({ search: this.search.value }))
    this.list.addEventListener('contextmenu', (event) => {
      const li = (event.target as HTMLElement).closest<HTMLElement>('li[data-key]')
      if (!li) return
      event.preventDefault()
      const entry = this.entries.find((e) => e.key === li.dataset.key)
      if (entry) onContextMenu(entry, event.clientX, event.clientY)
    })
  }

  show(entries: Entry[], sources: Source[]): void {
    this.entries = entries
    this.sources = sources
    this.render()
  }

  /** Brings the toolbar up to the state, which another section may have changed. */
  syncToolbar(): void {
    const { mode, sortBy, ascending, search } = this.state
    for (const button of this.modeButtons) button.classList.toggle('active', button.dataset.value === mode)
    for (const button of this.sortButtons) button.classList.toggle('active', button.dataset.value === sortBy)
    this.sortDir.textContent = ascending ? '↑' : '↓'
    if (this.search.value !== search) this.search.value = search
  }

  private change(change: Partial<ListState>): void {
    Object.assign(this.state, change)
    this.syncToolbar()
    this.render()
  }

  private render(): void {
    this.list.textContent = ''
    const query = this.state.search.trim().toLowerCase()
    const filtered = query ? this.entries.filter((e) => e.name.toLowerCase().includes(query)) : this.entries
    if (this.state.mode === 'tree') {
      for (const root of buildTree(filtered, this.sources)) this.list.append(this.renderFolder(root))
    } else {
      for (const entry of this.sorted(filtered)) this.list.append(this.renderFile(entry))
    }
  }

  private sorted(entries: Entry[]): Entry[] {
    return sortEntries(entries, this.state.sortBy, this.state.ascending)
  }

  private renderFolder(folder: TreeNode): HTMLElement {
    const li = document.createElement('li')
    li.className = 'tree-folder'

    const head = document.createElement('button')
    head.type = 'button'
    head.className = 'tree-folder-head'
    const chevron = document.createElement('span')
    chevron.className = 'tree-chevron'
    chevron.textContent = '▾'
    head.append(chevron, folder.name)

    const list = document.createElement('ul')
    head.addEventListener('click', () => {
      const collapsed = list.hidden
      list.hidden = !collapsed
      chevron.textContent = collapsed ? '▾' : '▸'
    })

    li.append(head, list)
    const children = [...folder.children].sort((a, b) => a.name.localeCompare(b.name))
    for (const child of children) list.append(this.renderFolder(child))
    for (const entry of this.sorted(folder.files)) list.append(this.renderFile(entry))
    return li
  }

  private renderFile(entry: Entry): HTMLElement {
    const li = document.createElement('li')
    li.dataset.key = entry.key
    const button = document.createElement('button')
    button.type = 'button'
    button.className = 'entry'
    button.textContent = entry.name
    button.title = entry.folder ? `${entry.folder}/${entry.name}` : entry.name
    button.addEventListener('click', () => this.onSelect(entry))
    li.append(button)
    return li
  }
}
