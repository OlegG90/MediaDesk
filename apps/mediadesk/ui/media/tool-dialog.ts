import { invoke } from '@tauri-apps/api/core'
import { attempt, button, el, find } from '../shared/dom'
import type { Entry } from '../shared/types'
import { readTracks } from './detail'
import { titleOf, type Subject } from './subject'
import type { VideoFile } from './tracks'

/** How many files are read at once: more of them would only wait for the disk. */
const AT_ONCE = 4

/** What can be done with the files. */
export interface Room {
  /** The name of the first new one. */
  name: string
  /** The space beside them. */
  free?: number
  /** The keys of those that can be changed themselves. */
  editable: string[]
  /** The program with which others could be too. */
  wanted?: string
}

/** A dialog and the tool it is for. */
interface About {
  /** The tool's id. */
  id: string
  title: string
  className: string
  /** What the dialog says under the file's name. */
  note: string
  /** What stands between the choices and the buttons. */
  more?: string
}

const template = ({ title, note, more = '' }: About): string => `
  <h2>${title}</h2>
  <p class="what"></p>
  <p class="about muted">${note}</p>
  <form>
    <div class="groups"></div>
    ${more}
    <div class="result"></div>
    <p class="hint muted" hidden></p>
    <p class="error" hidden></p>
    <p class="dialog-buttons"><button type="submit" class="primary"></button></p>
  </form>
`

/** A dialog that reads videos, offers a choice about them, and starts a tool with it. */
export abstract class ToolDialog {
  readonly element: HTMLElement
  /** Where the choices are. */
  protected readonly list: HTMLElement
  protected readonly result: HTMLElement
  protected readonly submit: HTMLButtonElement
  protected room: Room | null = null
  /** It was opened for a folder or a selection. */
  protected many = false
  /** The files there that the tool isn't for. */
  protected others: Entry[] = []
  protected reading = false
  protected starting = false
  private readonly id: string
  private readonly what: HTMLElement
  private readonly error: HTMLElement
  private readonly onStarted: () => void
  /** Counts the openings, so that what was read for an earlier one is dropped. */
  private turn = 0

  /** `onStarted` hears that the files are being worked on. */
  constructor(about: About, onStarted: () => void) {
    this.id = about.id
    this.onStarted = onStarted
    this.element = el('section', `dialog tool-dialog ${about.className}`)
    this.element.hidden = true
    this.element.setAttribute('role', 'dialog')
    this.element.setAttribute('aria-label', about.title)
    this.element.innerHTML = template(about)
    this.what = find(this.element, '.what')
    this.list = find(this.element, '.groups')
    this.result = find(this.element, '.result')
    this.error = find(this.element, '.error')
    this.submit = find<HTMLButtonElement>(this.element, '.primary')
    this.submit.after(button('cancel', ['Cancel'], () => this.hide()))
    this.element.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') this.hide()
    })
    // On a choice it would start the work too.
    this.list.addEventListener('keydown', (event) => {
      if (event.key === 'Enter' && event.target instanceof HTMLInputElement) event.preventDefault()
    })
    find(this.element, 'form').addEventListener('submit', (event) => {
      event.preventDefault()
      void this.start()
    })
  }

  /** Takes the files that were read, none at first, and returns the choices about them. */
  protected abstract take(files: VideoFile[]): HTMLElement[]
  /** Shows what the choice comes to. */
  protected abstract renderPlan(): void
  /** The files to work on, each with what the tool is to do. */
  protected abstract tasks(): { entry: Entry; options: object }[]

  show(subject: Subject): void {
    if (this.starting) return
    const { entries, many, others } = subject
    this.what.textContent = titleOf(subject)
    this.many = many
    this.others = others
    this.room = null
    this.error.hidden = true
    this.element.hidden = false
    find(this.element, '.cancel').focus()
    void this.read(entries)
  }

  hide(): void {
    if (this.starting) return
    this.turn++
    this.element.hidden = true
  }

  private async read(entries: Entry[]): Promise<void> {
    const turn = ++this.turn
    const read: (VideoFile | null)[] = entries.map(() => null)
    const failed: string[] = []
    let next = 0
    let done = 0
    this.reading = true
    const say = (): void => {
      const progress = this.many ? `Reading the tracks, ${done} of ${entries.length}…` : 'Reading the tracks…'
      this.list.replaceChildren(el('p', 'muted', progress))
    }
    const reader = async (): Promise<void> => {
      while (next < entries.length && turn === this.turn) {
        const i = next++
        try {
          read[i] = await readTracks(entries[i])
        } catch (why) {
          failed.push(`${entries[i].name}: ${String(why)}`)
        }
        done++
        if (turn === this.turn) say()
      }
    }
    this.take([])
    say()
    this.renderPlan()
    const room = invoke<Room>('room_beside', { id: this.id, keys: entries.map(({ key }) => key) }).catch(() => null)
    await Promise.all(Array.from({ length: AT_ONCE }, reader))
    const found = await room
    if (turn !== this.turn) return
    this.reading = false
    this.room = found
    const choices = this.take(read.filter((file) => file !== null))
    this.list.replaceChildren(...choices, ...failed.map((why) => el('p', 'error', why)))
    this.renderPlan()
    this.list.querySelector<HTMLInputElement>('input[type="checkbox"], input:checked')?.focus()
  }

  private async start(): Promise<void> {
    const tasks = this.tasks().map(({ entry: { key, size, mtime }, options }) => ({ key, size, mtime, options }))
    if (!tasks.length || this.starting) return
    let started = false
    this.starting = true
    this.renderPlan()
    await attempt(this.error, async () => {
      await invoke('run_tool', { id: this.id, files: tasks })
      started = true
    })
    this.starting = false
    this.renderPlan()
    if (!started) return
    this.hide()
    this.onStarted()
  }
}
