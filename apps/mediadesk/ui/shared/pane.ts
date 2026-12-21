import { button, el, redraw } from './dom'
import { icon, type IconName } from './icons'

export interface NavItem {
  id: string
  label: string
  icon: IconName
  /** Said when the pointer rests on it. */
  title?: string
  /** Shown faintly: it is out of reach. */
  away?: boolean
}

export interface NavGroup extends NavItem {
  items: NavItem[]
  /** The group is a page too: a click shows it, and folds it when it is shown. */
  isPage?: boolean
}

/** The navigation pane: the pages, some in foldable groups. */
export class NavPane {
  readonly element = el('nav', 'pane')
  private readonly onSelect: (id: string) => void
  private readonly entries: (NavItem | NavGroup)[]
  private readonly open = new Set<string>()
  private current = ''

  constructor(entries: (NavItem | NavGroup)[], onSelect: (id: string) => void) {
    this.entries = entries
    this.onSelect = onSelect
    this.element.setAttribute('aria-label', 'Navigation')
  }

  /** Marks the page shown; its group opens by itself. */
  select(id: string): void {
    this.current = id
    const group = this.entries.find((entry) => 'items' in entry && [entry, ...entry.items].some((item) => item.id === id))
    if (group) this.open.add(group.id)
    this.render()
  }

  /** Shows the entries as they are now. */
  render(): void {
    const content = this.entries.flatMap((entry) => ('items' in entry ? this.group(entry) : [this.item(entry)]))
    redraw(this.element, content, (element) => element.dataset.nav)
  }

  private group(group: NavGroup): HTMLElement[] {
    const { id, label, icon: name, items, isPage } = group
    if (isPage && !items.length) return [this.item(group)]
    const open = this.open.has(id)
    const head = button('nav-item nav-head', [icon(name), el('span', 'grow', label), icon('down')], () => {
      if (isPage && id !== this.current) return this.onSelect(id)
      if (!this.open.delete(id)) this.open.add(id)
      this.render()
    })
    head.dataset.nav = id
    if (id === this.current) head.setAttribute('aria-current', 'page')
    head.setAttribute('aria-expanded', String(open))
    return open ? [head, el('div', 'nav-items', ...items.map((item) => this.item(item)))] : [head]
  }

  private item({ id, label, icon: name, title, away }: NavItem): HTMLElement {
    const item = button('nav-item', [icon(name), el('span', 'grow', label)], () => this.onSelect(id))
    item.dataset.nav = id
    item.classList.toggle('away', !!away)
    if (title) item.title = title
    if (id === this.current) item.setAttribute('aria-current', 'page')
    return item
  }
}
