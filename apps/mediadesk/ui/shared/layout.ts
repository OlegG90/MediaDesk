import { button, el, keep, kept } from './dom'
import { icon, type IconName } from './icons'
import { LEFT, RIGHT, widths, type Range } from './widths'

/** One view of the right panel, shown under its tab. */
export interface SideView {
  id: string
  label: string
  icon: IconName
  element: HTMLElement
  /** Runs when the view comes in sight. */
  onShow?: () => void
}

const STEP = 10

/** One of the panels beside the content, as chosen; kept on this PC. */
class Side {
  private readonly name: string
  private readonly widthKey: string
  readonly range: Range
  open: boolean
  width: number

  constructor(name: string, widthKey: string, range: Range) {
    this.name = name
    this.widthKey = widthKey
    this.range = range
    this.open = kept(`${name}-open`, true, (value) => typeof value === 'boolean')
    this.width = kept(widthKey, range.usual, (value) => typeof value === 'number')
  }

  /** The width asked for, `null` while the panel is closed. */
  get wanted(): number | null {
    return this.open ? this.width : null
  }

  turn(open: boolean): void {
    this.open = open
    keep(`${this.name}-open`, open)
  }

  keepWidth(): void {
    keep(this.widthKey, this.width)
  }
}

/**
 * The window's layout: the navigation on the left, the views in tabs on the right, and the content, which takes
 * the room they leave. The bar above turns the panels on and off; dragging an edge changes a panel's width.
 */
export class Layout {
  private readonly layout: HTMLElement
  private readonly left = new Side('pane', 'pane-width', LEFT)
  private readonly right = new Side('side', 'side-width', RIGHT)
  private readonly nav: HTMLElement
  private readonly side = el('aside', 'side')
  private readonly views: SideView[]
  private readonly tabs: HTMLButtonElement[]
  private readonly tabList: HTMLElement
  private readonly leftButton = toggleButton('panelLeft', () => this.turn(this.left))
  private readonly rightButton = toggleButton('panelRight', () => this.turn(this.right))
  private readonly leftEdge: Edge
  private readonly rightEdge: Edge
  private shown: SideView

  /** Builds the bar before `layout` and the panels around the content in it. The first view is shown at the start. */
  constructor(layout: HTMLElement, nav: HTMLElement, views: SideView[]) {
    this.layout = layout
    this.nav = nav
    this.views = views
    this.shown = views[0]
    this.side.setAttribute('aria-label', 'Right panel')
    this.side.append(...views.map(({ element }) => element))
    this.tabs = views.map((view) => this.tab(view))
    this.tabList = el('div', 'side-tabs', ...this.tabs)
    this.tabList.setAttribute('role', 'tablist')
    this.tabList.setAttribute('aria-label', 'Right panel')
    this.tabList.addEventListener('keydown', (event) => this.onTabKey(event))
    layout.before(el('div', 'bar', this.leftButton, el('span', 'grow'), this.tabList, this.rightButton))

    this.leftEdge = this.edge(this.left, 'left', 'Left panel width')
    this.rightEdge = this.edge(this.right, 'right', 'Right panel width')
    layout.prepend(nav, this.leftEdge.element)
    layout.append(this.rightEdge.element, this.side)
    this.render()
    // A narrower window takes room from the panels first; a wider one gives it back.
    new ResizeObserver(() => this.fit()).observe(layout)
  }

  /** Brings a view in sight: opens the right panel at its tab. */
  show(id: string): void {
    this.shown = this.views.find((view) => view.id === id) ?? this.shown
    if (!this.right.open) this.right.turn(true)
    this.render()
    this.shown.onShow?.()
  }

  private turn(side: Side): void {
    side.turn(!side.open)
    this.render()
    if (side === this.right && side.open) this.shown.onShow?.()
  }

  private render(): void {
    const { left, right } = this
    this.nav.hidden = this.leftEdge.element.hidden = !left.open
    this.side.hidden = this.rightEdge.element.hidden = this.tabList.hidden = !right.open
    say(this.leftButton, left.open, 'left panel')
    say(this.rightButton, right.open, 'right panel')
    this.views.forEach((view, i) => {
      const on = view === this.shown
      view.element.hidden = !on
      this.tabs[i].setAttribute('aria-selected', String(on))
      this.tabs[i].tabIndex = on ? 0 : -1
    })
    this.fit()
  }

  /** Gives the panels their widths in the window as it is now. */
  private fit(): void {
    const { left, right } = this
    const now = widths(this.layout.clientWidth, { left: left.wanted, right: right.wanted })
    const { style } = document.documentElement
    style.setProperty('--pane-width', `${now.left}px`)
    style.setProperty('--side-width', `${now.right}px`)
    this.layout.classList.toggle('side-over', now.over)
    this.leftEdge.say(now.left, now.leftMost)
    this.rightEdge.say(now.right, now.rightMost)
  }

  private edge(side: Side, at: 'left' | 'right', label: string): Edge {
    return new Edge(at, label, side.range, (width, done) => {
      side.width = width
      this.fit()
      if (done) side.keepWidth()
    })
  }

  private tab({ id, label, icon: name, element }: SideView): HTMLButtonElement {
    const tab = button('quiet side-tab', [icon(name), el('span', '', label)], () => this.show(id))
    tab.id = `tab-${id}`
    tab.title = label
    tab.setAttribute('role', 'tab')
    tab.setAttribute('aria-label', label)
    element.setAttribute('role', 'tabpanel')
    element.setAttribute('aria-labelledby', tab.id)
    return tab
  }

  private onTabKey(event: KeyboardEvent): void {
    const { views } = this
    const at = views.indexOf(this.shown)
    const to: Record<string, number> = { ArrowLeft: at - 1, ArrowRight: at + 1, Home: 0, End: views.length - 1 }
    if (!(event.key in to)) return
    event.preventDefault()
    const next = (to[event.key] + views.length) % views.length
    this.show(views[next].id)
    this.tabs[next].focus()
  }
}

function toggleButton(name: IconName, click: () => void): HTMLButtonElement {
  return button('quiet icon-only', [icon(name)], click)
}

/** Says what the button does to the panel now. */
function say(toggle: HTMLButtonElement, open: boolean, panel: string): void {
  toggle.title = `${open ? 'Hide' : 'Show'} the ${panel}`
  toggle.setAttribute('aria-label', toggle.title)
  toggle.setAttribute('aria-expanded', String(open))
}

/** A panel's edge: drag it, or use the arrow keys, Home and End; a double click brings the usual width back. */
class Edge {
  readonly element = el('div', 'pane-edge')
  private width = 0
  private most = 0

  /** `choose` hears the width asked for, and whether the user is done with it. */
  constructor(at: 'left' | 'right', label: string, { min, usual }: Range, choose: (width: number, done: boolean) => void) {
    const { element } = this
    element.classList.add(`at-${at}`)
    element.tabIndex = 0
    element.title = "Drag to change the panel's width; double-click for the usual one"
    element.setAttribute('role', 'separator')
    element.setAttribute('aria-orientation', 'vertical')
    element.setAttribute('aria-label', label)
    element.setAttribute('aria-valuemin', String(min))

    element.addEventListener('pointerdown', (event) => {
      if (event.button !== 0) return
      event.preventDefault()
      element.setPointerCapture(event.pointerId)
      const from = event.clientX
      const { width } = this
      const move = (to: PointerEvent): void => choose(width + (at === 'left' ? to.clientX - from : from - to.clientX), false)
      element.addEventListener('pointermove', move)
      // Released, cancelled or taken away: the capture is lost in every case.
      element.addEventListener(
        'lostpointercapture',
        () => {
          element.removeEventListener('pointermove', move)
          // A mere click changes nothing: the width wanted may be more than there is room for now.
          if (this.width !== width) choose(this.width, true)
        },
        { once: true },
      )
    })
    element.addEventListener('dblclick', () => choose(usual, true))
    element.addEventListener('keydown', (event) => {
      const step = at === 'left' ? STEP : -STEP
      const to: Record<string, number> = { ArrowLeft: this.width - step, ArrowRight: this.width + step, Home: min, End: this.most }
      if (!(event.key in to)) return
      event.preventDefault()
      choose(Math.min(this.most, Math.max(min, to[event.key])), true)
    })
  }

  /** Hears the width the panel has got, and the most it could have. */
  say(width: number, most: number): void {
    this.width = width
    this.most = most
    this.element.setAttribute('aria-valuenow', String(width))
    this.element.setAttribute('aria-valuemax', String(most))
  }
}
