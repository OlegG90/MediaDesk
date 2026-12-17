/** The element a section's own markup is known to have. */
export function find<T extends HTMLElement = HTMLElement>(root: ParentNode, selector: string): T {
  const element = root.querySelector<T>(selector)
  if (!element) throw new Error(`no element matches ${selector}`)
  return element
}

/** Adds label and value pairs to a `<dl>`. */
export function renderRows(dl: HTMLElement, rows: [string, string][]): void {
  for (const [label, value] of rows) {
    const dt = document.createElement('dt')
    dt.textContent = label
    const dd = document.createElement('dd')
    dd.textContent = value
    dl.append(dt, dd)
  }
}

/** Shows an error in a `<dl>` in place of its rows. */
export function renderError(dl: HTMLElement, error: unknown): void {
  const dd = document.createElement('dd')
  dd.textContent = String(error)
  dl.append(dd)
}

/** A list item with a text and a Remove button. */
export function removableItem(text: string, remove: () => void): HTMLLIElement {
  const li = document.createElement('li')
  const span = document.createElement('span')
  span.textContent = text
  const button = document.createElement('button')
  button.type = 'button'
  button.textContent = 'Remove'
  button.addEventListener('click', remove)
  li.append(span, button)
  return li
}
