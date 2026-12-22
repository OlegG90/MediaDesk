import { attempt, el, find } from './dom'

type Control = HTMLInputElement | HTMLButtonElement

interface FormOptions {
  title: string
  /** The markup of the fields. */
  fields: string
  /** What the button says, and what it says while that runs. */
  submit: [string, string]
  /** Does it; the dialog stays open when the answer is false. */
  run: () => Promise<boolean>
  /** Runs when it closes. */
  onHide?: () => void
}

/** A dialog with a form. It stays until what it does ends, so that it can say how that went. */
export class FormDialog {
  readonly element = el('section', 'dialog')
  private readonly options: FormOptions
  private readonly heading = el('h2')
  private readonly error = el('p', 'error')
  private readonly submit: HTMLButtonElement
  private busy = false

  constructor(options: FormOptions) {
    this.options = options
    const form = el('form')
    form.autocomplete = 'off'
    form.innerHTML = options.fields
    const [label] = options.submit
    this.submit = el('button', 'primary', label)
    const cancel = el('button', '', 'Cancel')
    cancel.type = 'button'
    cancel.addEventListener('click', () => this.hide())
    this.element.setAttribute('role', 'dialog')
    this.element.hidden = this.error.hidden = true
    this.title = options.title
    form.append(this.error, el('p', 'dialog-buttons', this.submit, cancel))
    this.element.append(this.heading, form)
    this.element.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') this.hide()
    })
    form.addEventListener('submit', (event) => {
      event.preventDefault()
      void this.run()
    })
  }

  set title(title: string) {
    this.heading.textContent = title
    this.element.setAttribute('aria-label', title)
  }

  /** What the button says, and what it says while that runs. */
  set submitLabels(labels: [string, string]) {
    this.options.submit = labels
    this.submit.textContent = labels[0]
  }

  /** A field of the form. */
  input(selector: string): HTMLInputElement {
    return find<HTMLInputElement>(this.element, selector)
  }

  /** Opens it. One that is busy is open already, and its fields are to be left alone. */
  show(focus: HTMLInputElement): void {
    this.error.hidden = true
    this.element.hidden = false
    focus.focus()
  }

  get isBusy(): boolean {
    return this.busy
  }

  hide(): void {
    if (this.busy) return
    this.element.hidden = true
    this.options.onHide?.()
  }

  /** Runs a part of the form, such as choosing a folder, and shows why it failed. */
  attempt(part: () => Promise<unknown>): Promise<void> {
    return attempt(this.error, part)
  }

  private async run(): Promise<void> {
    const { activeElement } = document
    this.setBusy(true)
    let done = false
    await attempt(this.error, async () => (done = await this.options.run()))
    this.setBusy(false)
    if (done) this.hide()
    else if (activeElement instanceof HTMLElement && this.element.contains(activeElement)) activeElement.focus()
  }

  private setBusy(busy: boolean): void {
    this.busy = busy
    for (const control of this.element.querySelectorAll<Control>('input, button')) control.disabled = busy
    this.submit.textContent = this.options.submit[busy ? 1 : 0]
  }
}
