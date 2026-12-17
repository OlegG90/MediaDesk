import { attempt, find } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'

interface BreaderStatus {
  found: boolean
  path?: string
  configured?: string
}

export const breaderStatus = (): Promise<BreaderStatus> => invoke<BreaderStatus>('breader_status')

const TEMPLATE = `
  <h1>Books</h1>
  <p class="status muted"></p>
  <p class="error" hidden></p>
  <p><button type="button" class="primary" hidden>Open Book Reader</button></p>
`

/** The Books page: the books are in Book Reader, which has its own window. */
export class BooksPage {
  private readonly element: HTMLElement
  private readonly status: HTMLElement
  private readonly error: HTMLElement
  private readonly open: HTMLElement

  constructor(element: HTMLElement) {
    element.innerHTML = TEMPLATE
    this.element = element
    this.status = find(element, '.status')
    this.error = find(element, '.error')
    this.open = find(element, 'button')
    this.open.addEventListener('click', () => {
      void attempt(this.error, () => invoke('open_breader'))
    })
  }

  show(): void {
    this.element.hidden = false
    this.error.hidden = true
    breaderStatus().then(({ found }) => {
      this.open.hidden = !found
      this.status.textContent = found
        ? 'Your books are in Book Reader, which opens in its own window.'
        : 'Book Reader not found. Put breader.exe next to MediaHub, or set its path in Settings.'
    }, console.error)
  }

  hide(): void {
    this.element.hidden = true
  }
}
