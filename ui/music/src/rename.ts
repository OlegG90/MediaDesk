import { find, type Change, type Outcome, type Preview } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'

const TEMPLATE = `
  <h2>Rename by template</h2>
  <form class="inline-form" autocomplete="off">
    <input type="text" placeholder="%artist% - %title%" aria-label="Template" />
    <button type="button" class="preview">Preview</button>
  </form>
  <ul class="mono"></ul>
  <p><button type="button" class="apply primary" hidden>Apply</button></p>
`

/** Renames the library's music by a tag template: preview, then apply. */
export class RenameForm {
  readonly element = document.createElement('div')
  private readonly onRenamed: () => void
  private readonly template: HTMLInputElement
  private readonly list: HTMLElement
  private readonly applyButton: HTMLElement
  /** The preview on screen; null while there is none to apply. */
  private shown: Preview | null = null

  constructor(onRenamed: () => void) {
    this.onRenamed = onRenamed
    this.element.className = 'rename-view'
    this.element.innerHTML = TEMPLATE
    this.template = find<HTMLInputElement>(this.element, 'input')
    this.list = find(this.element, 'ul')
    this.applyButton = find(this.element, '.apply')
    // Apply renames what the preview shows, so an edited template needs a new one.
    this.template.addEventListener('input', () => {
      if (this.applyButton.hidden) return
      this.applyButton.hidden = true
      this.showLines([])
    })
    this.applyButton.addEventListener('click', () => void this.apply())
    find(this.element, '.preview').addEventListener('click', () => void this.preview())
    find(this.element, 'form').addEventListener('submit', (event) => {
      event.preventDefault()
      void this.preview()
    })
  }

  private async preview(): Promise<void> {
    const template = this.template.value.trim()
    if (!template) return
    try {
      const preview = await invoke<Preview>('plugin:music|rename_preview', { template })
      if (this.template.value.trim() !== template) return
      this.shown = preview
      const line = ({ oldName, newName, conflict }: Change): string =>
        `${oldName} → ${newName}${conflict ? ` (skipped: ${conflict})` : ''}`
      this.showLines([...preview.changes.map(line), ...preview.skipped.map(({ name, why }) => `${name}: ${why}`)])
      this.applyButton.hidden = preview.changes.every(({ conflict }) => conflict)
    } catch (error) {
      console.error(error)
    }
  }

  private async apply(): Promise<void> {
    if (!this.shown) return
    const { id, changes } = this.shown
    this.shown = null
    this.applyButton.hidden = true
    try {
      const keys = changes.map(({ key }) => key)
      const taken = changes.filter(({ conflict }) => conflict).map(({ oldName, conflict }) => `${oldName}: skipped, ${conflict}`)
      const { notes } = await invoke<Outcome>('plugin:music|rename_apply', { id, keys })
      this.showLines([...taken, ...notes])
    } catch (error) {
      this.showLines([String(error)])
    } finally {
      this.onRenamed()
    }
  }

  private showLines(lines: string[]): void {
    this.list.replaceChildren(
      ...lines.map((line) => {
        const li = document.createElement('li')
        li.textContent = line
        return li
      }),
    )
  }
}
