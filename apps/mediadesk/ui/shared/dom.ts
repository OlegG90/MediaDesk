/** The element the markup is known to have. */
export function find<T extends HTMLElement = HTMLElement>(root: ParentNode, selector: string): T {
  const element = root.querySelector<T>(selector)
  if (!element) throw new Error(`no element matches ${selector}`)
  return element
}

/** A new element with a class and its content. */
export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = '',
  ...content: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag)
  if (className) element.className = className
  element.append(...content)
  return element
}

/** A new button that runs `click`. */
export function button(className: string, content: (Node | string)[], click: (event: MouseEvent) => void): HTMLButtonElement {
  const element = el('button', className, ...content)
  element.type = 'button'
  element.addEventListener('click', click)
  return element
}

/** A settings card: a title, a note under it, and what it offers at the end. */
export function card(title: string, note: Node, ...controls: HTMLElement[]): HTMLLIElement {
  return el('li', 'card', el('div', 'card-text', title, note), ...controls)
}

/** What something in the settings is for, beside its name. */
export const kindTags = (kinds: string[]): HTMLElement => el('span', 'kinds', ...kinds.map((kind) => el('span', 'kind', kind)))

/** Facts, each a name and a value. */
export function factList(rows: [string, string][]): HTMLElement {
  return el('dl', 'facts', ...rows.flatMap(([label, value]) => [el('dt', '', label), el('dd', '', value)]))
}

/** Replaces a container's content; what had the focus gets it back: itself, or the new control found by `idOf`. */
export function redraw(container: HTMLElement, content: Node[], idOf: (element: HTMLElement) => string | undefined): void {
  const active = document.activeElement
  const id = active instanceof HTMLElement && container.contains(active) ? idOf(active) : undefined
  container.replaceChildren(...content)
  if (active instanceof HTMLElement && container.contains(active)) active.focus({ preventScroll: true })
  if (!id || container.contains(active)) return
  const again = [...container.querySelectorAll<HTMLElement>('button, input, select')].find((b) => idOf(b) === id)
  again?.focus({ preventScroll: true })
}

/** Runs a change and shows in `message` why it failed, if it did. */
export async function attempt(message: HTMLElement, change: () => Promise<unknown>): Promise<void> {
  message.hidden = true
  try {
    await change()
  } catch (error) {
    message.textContent = String(error)
    message.hidden = false
  }
}

let pressed = false
for (const type of ['pointerdown', 'pointerup', 'pointercancel']) {
  window.addEventListener(type, () => (pressed = type === 'pointerdown'), { capture: true })
}

/** Waits while a button is held down: redrawing what is under it would lose the click. */
export async function whenReleased(): Promise<void> {
  while (pressed) {
    await new Promise((resolve) => {
      for (const type of ['pointerup', 'pointercancel']) window.addEventListener(type, resolve, { once: true })
    })
    // The click comes right after the release.
    await new Promise((resolve) => setTimeout(resolve))
  }
}

/** Reads a value kept on this PC, or `fallback` when there is none that fits. */
export function kept<T>(key: string, fallback: T, fits: (value: unknown) => value is T): T {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(key) ?? 'null')
    return fits(value) ? value : fallback
  } catch {
    return fallback
  }
}

export function keep(key: string, value: unknown): void {
  try {
    localStorage.setItem(key, JSON.stringify(value))
  } catch {
    // Not kept: it still applies until the app closes.
  }
}
