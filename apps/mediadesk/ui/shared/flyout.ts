import { button, el } from './dom'
import { icon } from './icons'

export interface FlyoutItem {
  label: string
  /** A smaller line under the label. */
  note?: string
  run: () => void
  /** Shown as one of several choices, with a mark on the current one. */
  checked?: boolean
  /** With `checked`: turned on and off by itself. */
  toggle?: boolean
  count?: number
  disabled?: boolean
  /** Opens a submenu with these instead of running. */
  items?: () => Promise<FlyoutEntry[]>
}

export type FlyoutEntry = FlyoutItem | { heading: string } | 'separator'

export interface Point {
  x: number
  y: number
}

/** Opens a menu under a button, or at a point. What is below it waits until it closes; a menu at a point lets a click on a row through. */
export function openFlyout(at: HTMLElement | Point, entries: FlyoutEntry[]): void {
  const opener = document.activeElement
  const backdrop = el('div', 'flyout-backdrop')
  const close = (): void => {
    backdrop.remove()
    window.removeEventListener('resize', close)
    if (opener instanceof HTMLElement) opener.focus({ preventScroll: true })
  }
  backdrop.addEventListener('click', (event) => {
    if (event.target !== backdrop) return
    close()
    if (at instanceof HTMLElement) return
    // The click that leaves a row's menu is a click on the row below it too, as in Explorer.
    const { clientX, clientY, ctrlKey, shiftKey } = event
    const row = document.elementFromPoint(clientX, clientY)?.closest<HTMLButtonElement>('.entry:enabled')
    row?.focus({ preventScroll: true })
    row?.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, clientX, clientY, ctrlKey, shiftKey }))
  })
  // A right click is meant for what is below: its menu takes the place of this one.
  backdrop.addEventListener('contextmenu', (event) => {
    if (event.target !== backdrop) return
    event.preventDefault()
    close()
    const { clientX, clientY, button } = event
    const below = document.elementFromPoint(clientX, clientY)
    below?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX, clientY, button }))
  })
  window.addEventListener('resize', close)

  const menu = buildMenu(entries, close, close)
  backdrop.append(menu)
  document.body.append(backdrop)
  let { x, y } = at as Point
  if (at instanceof HTMLElement) {
    const box = at.getBoundingClientRect()
    x = box.left
    y = box.bottom + 4
  }
  place(menu, x, y)
  focusFirst(menu)
}

/** Counts the menus asked for: one that is still being read gives way to a later one. */
let latest = 0
// So does one when something else is clicked or pressed meanwhile.
for (const event of ['pointerdown', 'keydown']) window.addEventListener(event, () => latest++, { capture: true })

/** Opens a menu once its entries are read, unless something else was done by then. */
export async function openFlyoutLater(at: HTMLElement | Point, load: () => Promise<FlyoutEntry[]>): Promise<void> {
  const turn = ++latest
  const entries = await load()
  if (turn === latest) openFlyout(at, entries)
}

/** Puts a menu at a point, or as near as the window allows. */
function place(menu: HTMLElement, x: number, y: number): void {
  menu.style.left = `${Math.max(4, Math.min(x, window.innerWidth - menu.offsetWidth - 4))}px`
  menu.style.top = `${Math.max(4, Math.min(y, window.innerHeight - menu.offsetHeight - 4))}px`
}

const itemsOf = (menu: HTMLElement): HTMLButtonElement[] => [
  ...menu.querySelectorAll<HTMLButtonElement>('.flyout-item:enabled'),
]

/** Focuses the current choice, or the first item. With every item off the menu itself takes the keys. */
function focusFirst(menu: HTMLElement): void {
  const items = itemsOf(menu)
  const current = items.find((item) => item.getAttribute('aria-checked') === 'true') ?? items[0] ?? menu
  current.focus()
}

/** How long a submenu stays when the pointer crosses other items on its way there. */
const LEAVE_DELAY = 250

/** One menu: `back` leaves it, `closeAll` leaves every menu. */
function buildMenu(entries: FlyoutEntry[], back: () => void, closeAll: () => void): HTMLElement {
  const menu = el('div', 'flyout')
  menu.setAttribute('role', 'menu')
  menu.tabIndex = -1

  /** The open submenu and the item it belongs to. */
  let sub: { owner: HTMLButtonElement; menu: HTMLElement } | undefined
  let leaving = 0
  const closeSub = (): void => {
    if (sub?.menu.contains(document.activeElement)) sub.owner.focus()
    sub?.owner.setAttribute('aria-expanded', 'false')
    sub?.menu.remove()
    sub = undefined
  }
  const openSub = async (owner: HTMLButtonElement, load: () => Promise<FlyoutEntry[]>): Promise<void> => {
    if (sub?.owner === owner) return
    closeSub()
    const show = (content: FlyoutEntry[]): HTMLElement => {
      const child = buildMenu(content, closeSub, closeAll)
      child.addEventListener('pointerenter', () => clearTimeout(leaving))
      menu.after(child)
      const box = owner.getBoundingClientRect()
      const fits = box.right + child.offsetWidth <= window.innerWidth
      place(child, fits ? box.right : box.left - child.offsetWidth, box.top - 5)
      return child
    }
    const loading = { owner, menu: show([{ label: 'Loading…', run: () => {}, disabled: true }]) }
    sub = loading
    owner.setAttribute('aria-expanded', 'true')
    const content = await load().catch((error): FlyoutEntry[] => [{ label: String(error), run: () => {}, disabled: true }])
    // Left in the meantime.
    if (sub !== loading || !menu.isConnected) return
    const focused = loading.menu.contains(document.activeElement)
    loading.menu.remove()
    loading.menu = show(content)
    if (focused) focusFirst(loading.menu)
  }

  for (const entry of entries) {
    if (entry === 'separator') menu.append(el('div', 'flyout-separator'))
    else if ('heading' in entry) menu.append(el('div', 'flyout-heading', entry.heading))
    else {
      const { label, note, run, checked, toggle, count, disabled = false, items: load } = entry
      const item = button('flyout-item', [el('span', 'grow', label, ...(note ? [el('div', 'note', note)] : []))], () => {
        if (load) {
          void openSub(item, load)
          if (sub) focusFirst(sub.menu)
          return
        }
        closeAll()
        run()
      })
      const choice = toggle ? 'menuitemcheckbox' : 'menuitemradio'
      item.setAttribute('role', checked === undefined ? 'menuitem' : choice)
      if (checked !== undefined) {
        item.setAttribute('aria-checked', String(checked))
        item.prepend(icon('check'))
      }
      if (count !== undefined) item.append(el('span', 'muted', String(count)))
      if (load) {
        item.setAttribute('aria-haspopup', 'menu')
        item.setAttribute('aria-expanded', 'false')
        item.append(icon('right'))
      }
      item.addEventListener('pointerenter', () => {
        clearTimeout(leaving)
        if (load && !disabled) void openSub(item, load)
        else if (sub) leaving = window.setTimeout(closeSub, LEAVE_DELAY)
      })
      item.disabled = disabled
      menu.append(item)
    }
  }

  menu.addEventListener('keydown', (event) => {
    const items = itemsOf(menu)
    const active = document.activeElement as HTMLButtonElement
    const index = items.indexOf(active)
    const to: Record<string, number> = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: -1 }
    if (event.key === 'Tab') closeAll()
    else if (event.key === 'Escape' || (event.key === 'ArrowLeft' && back !== closeAll)) back()
    else if (event.key === 'ArrowRight' && active.getAttribute('aria-haspopup')) active.click()
    else if (event.key in to) items.at(to[event.key] % items.length)?.focus()
    else return
    event.preventDefault()
  })
  return menu
}
