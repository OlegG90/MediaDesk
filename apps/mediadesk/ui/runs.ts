import { invoke } from '@tauri-apps/api/core'
import { fileNote, fileSize, outcome, timeLeft, type FileRun, type Progress } from './outcome'
import { button, el, keep, kept, whenReleased } from './shared/dom'
import { icon, type IconName } from './shared/icons'
import { say } from './shared/layout'

/** What became of the originals. */
interface Replaced {
  done: number
  /** How many new files have the names of theirs. */
  named: number
  notes: string[]
}

const CHECK = 400

/** Whether the list of the files is open, kept on this PC. */
const OPEN = 'runs-open'

const LOOKS: Record<FileRun['state'], [IconName, string]> = {
  waiting: ['clock', 'muted'],
  running: ['play', 'accent'],
  made: ['check', 'good'],
  edited: ['check', 'good'],
  failed: ['warning', 'warn'],
  stopped: ['close', 'muted'],
}

/** The strip at the bottom of the window: how far the tools are, then what came of them. */
export class RunStrip {
  readonly element = el('div', 'runs')
  private readonly text = el('span', 'grow')
  private readonly note = el('span', 'muted')
  private readonly bar = el('progress')
  private readonly notes = el('ul', 'runs-notes error')
  private readonly list = el('ul', 'runs-files')
  private readonly buttons = el('div', 'runs-buttons')
  private readonly stop = button('stop', ['Stop'], () => void invoke('stop_tools').catch(console.error))
  private readonly remove = button('delete', [], () => void this.replace())
  private readonly close = this.closeButton()
  private readonly opener = button('quiet icon-only', [], () => this.toggle())
  private open = kept(OPEN, false, (value) => typeof value === 'boolean')
  private files: FileRun[] = []
  /** What each row of the list shows, to redraw only those that change. */
  private drawn: string[] = []
  /** The row of the file at work when the list was last drawn. */
  private atWork = -1
  /** What wasn't done and why: of the files, and of deleting the originals. */
  private said: { files: string[]; originals: string[] } = { files: [], originals: [] }
  private watching = false
  /** A tool was started while the last answer was on its way. */
  private again = false

  constructor() {
    this.element.hidden = true
    this.text.setAttribute('role', 'status')
    this.bar.setAttribute('aria-label', 'Progress')
    this.bar.max = 100
    const head = el('div', 'runs-head', this.text, this.note)
    this.list.id = 'runs-files'
    this.opener.setAttribute('aria-controls', this.list.id)
    this.buttons.append(this.opener, this.stop, this.remove, this.close)
    this.element.append(el('div', 'grow', head, this.bar, this.notes), this.buttons, this.list)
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
    this.files = progress.state === 'idle' ? [] : progress.files
    if (progress.state === 'running') {
      const { doing, name, at, total, percent, left } = progress
      // The open list says which file it is.
      const text = [doing, !this.isOpen && name].filter(Boolean).join(' · ')
      // Said aloud when it changes, and not more often.
      if (this.text.textContent !== text) this.text.textContent = text
      const parts = total > 1 ? [`${at} of ${total}`, `${percent}% of all`] : [`${percent}%`]
      if (left != null) parts.push(timeLeft(left))
      this.note.textContent = parts.join(' · ')
      this.bar.value = percent
      this.said = { files: [], originals: [] }
    } else if (progress.state === 'over') {
      const { made, edited, notes, stopped, replaceable } = progress
      this.text.textContent = outcome(progress)
      const originals = stopped || !made.length ? 'The originals are as they were.' : 'The originals are still there.'
      const ofNew = made.length && !stopped ? 'The originals of the new files are still there.' : ''
      this.note.textContent = edited.length ? ofNew : originals
      this.said = { files: notes, originals: [] }
      this.remove.hidden = stopped || !replaceable
      this.remove.textContent = replaceable === 1 ? 'Delete the original…' : 'Delete the originals…'
    }
    this.showFiles()
  }

  /** One file needs no list: the strip says it all. */
  private get isOpen(): boolean {
    return this.open && this.files.length > 1
  }

  private toggle(): void {
    this.open = !this.open
    keep(OPEN, this.open)
    this.showFiles()
  }

  /** The files one by one if the list is open, else only what went wrong with them. */
  private showFiles(): void {
    const open = this.isOpen
    this.opener.hidden = this.files.length < 2
    if (this.opener.getAttribute('aria-expanded') !== String(open)) {
      say(this.opener, open, 'files')
      this.opener.replaceChildren(icon(open ? 'down' : 'up'))
    }
    const notes = [...(open ? [] : this.said.files), ...this.said.originals]
    this.notes.hidden = !notes.length
    this.notes.replaceChildren(...notes.map((note) => el('li', '', note)))
    this.list.hidden = !open
    if (open) this.drawFiles()
    else {
      this.drawn = []
      this.atWork = -1
    }
  }

  private drawFiles(): void {
    const looks = this.files.map((file) => JSON.stringify(file))
    // Another file has begun, or the list has just been opened.
    const at = this.files.findIndex((file) => file.state === 'running')
    while (this.list.children.length > looks.length) this.list.lastElementChild?.remove()
    looks.forEach((look, i) => {
      if (this.drawn[i] === look && this.list.children[i]) return
      const row = fileRow(this.files[i])
      if (this.list.children[i]) this.list.children[i].replaceWith(row)
      else this.list.append(row)
    })
    this.drawn = looks
    if (at >= 0 && at !== this.atWork) this.list.children[at].scrollIntoView({ block: 'nearest' })
    this.atWork = at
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
      this.said.originals = notes
    } catch (why) {
      this.said.originals = [String(why)]
    } finally {
      this.remove.disabled = false
      this.showFiles()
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
}

/** A row of the list: the file, how far it is or what came of it, and its size. */
function fileRow(file: FileRun): HTMLElement {
  const [name, tone] = file.why ? LOOKS.failed : LOOKS[file.state]
  const sign = icon(name)
  sign.classList.add(tone)
  const note = el('span', file.why ? 'runs-note warn' : file.state === 'running' ? 'runs-note' : 'runs-note muted', fileNote(file))
  const title = el('span', file.state === 'waiting' ? 'muted' : '', file.name)
  const row = el('li', '', sign, title, note, el('span', 'runs-size muted', fileSize(file)))
  if (file.state === 'running') {
    const bar = el('progress')
    bar.setAttribute('aria-label', file.name)
    bar.max = 100
    bar.value = file.percent
    row.append(bar)
  }
  return row
}
