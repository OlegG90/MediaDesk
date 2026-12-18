import { button, el, keep, kept, redraw } from './dom'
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

const WIDTH_KEY = 'pane-width'
const MIN = 160
const MAX = 400
const USUAL = 240
const STEP = 10
/** Room the content keeps beside the pane. */
const CONTENT = 420

/** The navigation pane: the pages, some in foldable groups, and an edge that changes its width. */
export class NavPane {
  private readonly nav = el('nav', 'pane')
  private readonly onSelect: (id: string) => void
  private readonly entries: (NavItem | NavGroup)[]
  private readonly open = new Set<string>()
  private current = ''

  /** Builds the pane at the start of `layout`, which puts the content beside it. */
  constructor(layout: HTMLElement, entries: (NavItem | NavGroup)[], onSelect: (id: string) => void) {
    this.entries = entries
    this.onSelect = onSelect
    this.nav.setAttribute('aria-label', 'Navigation')
    layout.prepend(this.nav, paneEdge(layout))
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
    redraw(this.nav, content, (element) => element.dataset.nav)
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

/** The pane's edge: drag it, or use the arrow keys, Home and End; a double click brings the usual width back. */
function paneEdge(layout: HTMLElement): HTMLElement {
  const edge = el('div', 'pane-edge')
  edge.tabIndex = 0
  edge.title = "Drag to change the pane's width; double-click for the usual one"
  edge.setAttribute('role', 'separator')
  edge.setAttribute('aria-orientation', 'vertical')
  edge.setAttribute('aria-label', 'Navigation pane width')
  edge.setAttribute('aria-valuemin', String(MIN))

  let wanted = kept(WIDTH_KEY, USUAL, (value) => typeof value === 'number')
  let width = USUAL
  const most = (): number => Math.max(MIN, Math.min(MAX, layout.clientWidth - CONTENT))
  const apply = (): void => {
    width = Math.round(Math.min(most(), Math.max(MIN, wanted)))
    layout.style.setProperty('--pane-width', `${width}px`)
    edge.setAttribute('aria-valuenow', String(width))
    edge.setAttribute('aria-valuemax', String(most()))
  }
  const choose = (to: number): void => {
    wanted = to
    apply()
  }
  const save = (): void => keep(WIDTH_KEY, width)
  apply()
  // A narrower window takes room from the pane first; a wider one gives it back.
  new ResizeObserver(apply).observe(layout)

  edge.addEventListener('pointerdown', (event) => {
    if (event.button !== 0) return
    event.preventDefault()
    edge.setPointerCapture(event.pointerId)
    const { left } = layout.getBoundingClientRect()
    const move = (to: PointerEvent): void => choose(to.clientX - left)
    edge.addEventListener('pointermove', move)
    // Released, cancelled or taken away: the capture is lost in every case.
    edge.addEventListener(
      'lostpointercapture',
      () => {
        edge.removeEventListener('pointermove', move)
        save()
      },
      { once: true },
    )
  })
  edge.addEventListener('dblclick', () => {
    choose(USUAL)
    save()
  })
  edge.addEventListener('keydown', (event) => {
    const to: Record<string, number> = { ArrowLeft: width - STEP, ArrowRight: width + STEP, Home: MIN, End: most() }
    if (!(event.key in to)) return
    event.preventDefault()
    choose(to[event.key])
    save()
  })
  return edge
}
