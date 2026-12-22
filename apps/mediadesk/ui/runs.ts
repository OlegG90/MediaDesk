import { invoke } from '@tauri-apps/api/core'
import { outcome, timeLeft, type Progress } from './outcome'
import { button, el, whenReleased } from './shared/dom'
import { icon } from './shared/icons'

/** What became of the originals. */
interface Replaced {
  done: number
  /** How many new files have the names of theirs. */
  named: number
  notes: string[]
}

const CHECK = 400

/** The strip at the bottom of the window: how far the tools are, then what came of them. */
export class RunStrip {
  readonly element = el('div', 'runs')
  private readonly text = el('span', 'grow')
  private readonly note = el('span', 'muted')
  private readonly bar = el('progress')
  private readonly notes = el('ul', 'runs-notes error')
  private readonly buttons = el('div', 'runs-buttons')
  private readonly stop = button('stop', ['Stop'], () => void invoke('stop_tools').catch(console.error))
  private readonly remove = button('delete', [], () => void this.replace())
  private readonly close = this.closeButton()
  private watching = false
  /** A tool was started while the last answer was on its way. */
  private again = false

  constructor() {
    this.element.hidden = true
    this.text.setAttribute('role', 'status')
    this.bar.setAttribute('aria-label', 'Progress')
    this.bar.max = 100
    const head = el('div', 'runs-head', this.text, this.note)
    this.buttons.append(this.stop, this.remove, this.close)
    this.element.append(el('div', 'grow', head, this.bar, this.notes), this.buttons)
  }

  /** Follows the tools until they are done. */
  async watch(): Promise<void> {
    this.again = true
    if (this.watching) return
    this.watching = true
    try {
      for (;;) {
        this.again = false
        const progress = await invoke<Progress>('tool_progress')
        await whenReleased()
        this.show(progress)
        if (progress.state !== 'running' && !this.again) return
        await new Promise((resolve) => setTimeout(resolve, CHECK))
      }
    } finally {
      this.watching = false
    }
  }

  private show(progress: Progress): void {
    const running = progress.state === 'running'
    this.element.hidden = progress.state === 'idle'
    this.bar.hidden = this.stop.hidden = !running
    this.close.hidden = running
    this.remove.hidden = true
    if (progress.state === 'running') {
      const { doing, name, at, total, percent, left } = progress
      const text = [doing, name].filter(Boolean).join(' · ')
      // Said aloud when it changes, and not more often.
      if (this.text.textContent !== text) this.text.textContent = text
      const parts = [total > 1 && `${at} of ${total}`, `${percent}%`, left !== undefined && timeLeft(left)]
      this.note.textContent = parts.filter(Boolean).join(' · ')
      this.bar.value = ((at - 1 + percent / 100) / total) * 100
      this.showNotes([])
    } else if (progress.state === 'over') {
      const { made, edited, notes, stopped, replaceable } = progress
      this.text.textContent = outcome(progress)
      const originals = stopped || !made.length ? 'The originals are as they were.' : 'The originals are still there.'
      const ofNew = made.length && !stopped ? 'The originals of the new files are still there.' : ''
      this.note.textContent = edited.length ? ofNew : originals
      this.showNotes(notes)
      this.remove.hidden = stopped || !replaceable
      this.remove.textContent = replaceable === 1 ? 'Delete the original…' : 'Delete the originals…'
    }
  }

  /** Puts the originals into the Recycle Bin, where Windows may ask; the new files get their names. */
  private async replace(): Promise<void> {
    this.remove.disabled = true
    try {
      const { done, named, notes } = await invoke<Replaced>('replace_originals')
      const now = await invoke<Progress>('tool_progress')
      // Other files may be in the works already.
      if (now.state !== 'over') return
      this.show(now)
      if (done) {
        this.text.textContent = done === 1 ? 'The original is deleted' : `${done} originals are deleted`
        const names = done === 1 ? 'The new file has its name.' : 'The new files have their names.'
        this.note.textContent = named === done ? names : ''
      }
      this.showNotes([...now.notes, ...notes])
    } catch (why) {
      this.showNotes([String(why)])
    } finally {
      this.remove.disabled = false
    }
  }

  private closeButton(): HTMLButtonElement {
    const close = button('quiet icon-only close', [icon('close')], () => {
      this.element.hidden = true
      void invoke('forget_tools').catch(console.error)
    })
    close.setAttribute('aria-label', 'Close')
    return close
  }

  private showNotes(notes: string[]): void {
    this.notes.hidden = !notes.length
    this.notes.replaceChildren(...notes.map((note) => el('li', '', note)))
  }
}
