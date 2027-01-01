import { fate, things, WORDS } from './library-fix'
import { place, type Finding, type Fix } from './library-report'
import { button, el } from './shared/dom'

/** What a fix writes into a book, or what was found. */
export function change({ text, changes }: Finding): HTMLElement {
  if (!changes.length) return el('div', '', text)
  const rows = changes.flatMap(({ what, old, new: now }) => [
    el('div', '', `${old || 'Nothing'} → ${now}`),
    el('div', 'note muted', `${what} in the file → as in Calibre`),
  ])
  return el('div', '', ...rows)
}

/** The dialog that shows what a fix will do to each file, and does it only then. */
export class FixDialog {
  readonly element = el('div', 'scrim')
  private readonly dialog = el('section', 'dialog fix')
  private back: Element | null = null

  constructor() {
    this.element.hidden = true
    this.element.append(this.dialog)
    this.dialog.setAttribute('role', 'dialog')
    this.dialog.setAttribute('aria-modal', 'true')
    this.element.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') this.hide()
      if (event.key !== 'Tab') return
      // The page behind waits.
      const controls = [...this.dialog.querySelectorAll<HTMLElement>('button, [tabindex]')]
      const next = controls.indexOf(document.activeElement as HTMLElement) + (event.shiftKey ? -1 : 1)
      controls.at(next % controls.length)?.focus()
      event.preventDefault()
    })
  }

  show(kind: string, fix: Fix, findings: Finding[], hasBin: boolean, run: () => void): void {
    const words = WORDS[fix]
    const files = things(kind, findings.length)
    const title = words.title(files)
    this.dialog.setAttribute('aria-label', title)
    const row = (finding: Finding): HTMLElement => {
      const where = el('div', 'note muted path', place(finding.path))
      where.title = finding.path
      return el('li', '', el('div', 'what', el('div', '', finding.name), where), change(finding))
    }
    const list = el('ul', '', ...findings.map(row))
    list.tabIndex = 0
    list.setAttribute('aria-label', 'What changes')
    const go = button(hasBin ? 'primary' : 'danger', [words.go(files)], () => {
      this.hide()
      run()
    })
    const cancel = button('', ['Cancel'], () => this.hide())
    const notice = el('p', hasBin ? 'notice plain' : 'notice', fate(fix, hasBin))
    this.dialog.replaceChildren(el('h2', '', title), el('p', '', words.what), list, notice, el('p', 'dialog-buttons', go, cancel))
    this.back = document.activeElement
    this.element.hidden = false
    cancel.focus()
  }

  hide(): void {
    if (this.element.hidden) return
    this.element.hidden = true
    if (this.back instanceof HTMLElement) this.back.focus()
  }
}
