import { button, el, keep, kept, redraw } from './dom'
import { icon, type IconName } from './icons'

interface NavItem {
  id: string
  label: string
  icon: IconName
}

const WIDTH_KEY = 'pane-width'
const MIN = 160
const MAX = 400
const USUAL = 240
const STEP = 10
/** Room the content keeps beside the pane. */
const CONTENT = 420

/** The navigation pane: the pages, and an edge that changes its width. After Book Reader's. */
export class NavPane {
  private readonly nav = el('nav', 'pane')
  private readonly onSelect: (id: string) => void
  private readonly items: NavItem[]
  private current = ''

  /** Builds the pane at the start of `layout`, which puts the content beside it. */
  constructor(layout: HTMLElement, items: NavItem[], onSelect: (id: string) => void) {
    this.items = items
    this.onSelect = onSelect
    this.nav.setAttribute('aria-label', 'Navigation')
    layout.prepend(this.nav, paneEdge(layout))
  }

  /** Marks the page shown. */
  select(id: string): void {
    this.current = id
    redraw(this.nav, this.items.map((item) => this.item(item)), (element) => element.dataset.nav)
  }

  private item({ id, label, icon: name }: NavItem): HTMLElement {
    const item = button('nav-item', [icon(name), el('span', 'grow', label)], () => this.onSelect(id))
    item.dataset.nav = id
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
