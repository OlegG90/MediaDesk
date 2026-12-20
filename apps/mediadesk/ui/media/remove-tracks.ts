import { invoke } from '@tauri-apps/api/core'
import { newFiles } from '../outcome'
import { attempt, button, el, factList, find } from '../shared/dom'
import { formatSize } from '../shared/format'
import type { Entry } from '../shared/types'
import { readTracks } from './detail'
import { trackText } from './details'
import { isText, trackLine } from './stream'
import { groupFiles, planOf, type Plan, type TrackGroup, type VideoFile } from './tracks'

export const REMOVE_TRACKS = 'tool:remove-tracks'

/** How many files are read at once: more of them would only wait for the disk. */
const AT_ONCE = 4

/** Where the new files go. */
interface Room {
  /** The name of the first one. */
  name: string
  free?: number
}

const TEMPLATE = `
  <h2>Remove tracks</h2>
  <p class="what"></p>
  <p class="muted">Ticked tracks stay. The picture and sound aren't re-encoded.</p>
  <form>
    <div class="groups"></div>
    <p class="notice silent" hidden>No audio track is left: the new file would have no sound.</p>
    <div class="result"></div>
    <p class="error" hidden></p>
    <p class="dialog-buttons"><button type="submit" class="primary"></button></p>
  </form>
`

/** The dialog that chooses the tracks to leave out of a video, or of all the videos in a folder. */
export class RemoveTracksDialog {
  readonly element = el('section', 'dialog tracks-dialog')
  private readonly what: HTMLElement
  private readonly list: HTMLElement
  private readonly silent: HTMLElement
  private readonly result: HTMLElement
  private readonly error: HTMLElement
  private readonly submit: HTMLButtonElement
  private readonly onStarted: () => void
  private groups: TrackGroup[] = []
  private room: Room | null = null
  /** It was opened for a folder. */
  private many = false
  private reading = false
  private starting = false
  /** Counts the openings, so that what was read for an earlier one is dropped. */
  private turn = 0

  /** `onStarted` hears that the new files are being made. */
  constructor(onStarted: () => void) {
    this.onStarted = onStarted
    this.element.hidden = true
    this.element.setAttribute('role', 'dialog')
    this.element.setAttribute('aria-label', 'Remove tracks')
    this.element.innerHTML = TEMPLATE
    this.what = find(this.element, '.what')
    this.list = find(this.element, '.groups')
    this.silent = find(this.element, '.silent')
    this.result = find(this.element, '.result')
    this.error = find(this.element, '.error')
    this.submit = find<HTMLButtonElement>(this.element, '.primary')
    this.submit.after(button('cancel', ['Cancel'], () => this.hide()))
    this.element.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') this.hide()
    })
    find(this.element, 'form').addEventListener('submit', (event) => {
      event.preventDefault()
      void this.start()
    })
  }

  /** Opens it for the videos of a folder, or for one of them; `what` says which. */
  show(what: string, entries: Entry[], many: boolean): void {
    if (this.starting) return
    this.what.textContent = what
    this.many = many
    this.groups = []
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
    say()
    this.renderPlan()
    const room = invoke<Room>('room_beside', { key: entries[0].key }).catch(() => null)
    await Promise.all(Array.from({ length: AT_ONCE }, reader))
    const found = await room
    if (turn !== this.turn) return
    this.reading = false
    this.room = found
    this.groups = groupFiles(read.filter((file) => file !== null))
    this.list.replaceChildren(
      ...this.groups.map((group, i) => this.section(group, i)),
      ...failed.map((why) => el('p', 'error', why)),
    )
    this.renderPlan()
    this.list.querySelector('input')?.focus()
  }

  /** The tracks of a group, each with a tick. */
  private section(group: TrackGroup, number: number): HTMLElement {
    const { files, tracks, kept } = group
    const section = el('section')
    if (this.many) {
      const names = files.map(({ entry }) => entry.name)
      const same = files.length === 1 ? `1 file has ${number ? 'other' : 'these'} tracks` : `${files.length} files have the same tracks`
      const which = names.length > 2 ? `${names[0]} … ${names[names.length - 1]}` : names.join(', ')
      const head = el('div', 'tracks-of', el('b', '', same), el('div', 'note muted', which))
      head.title = names.join('\n')
      section.append(head)
    }
    for (const [type, title] of [['audio', 'Audio'], ['subtitle', 'Subtitles']]) {
      const rows = tracks.flatMap((track, i) => {
        if (track.codecType !== type) return []
        const tick = el('input')
        tick.type = 'checkbox'
        tick.checked = kept[i]
        const line = trackLine(track)
        const row = el('label', '', tick, ...trackText({ ...line, size: line.size ?? (isText(track) ? 'under 1 MB' : 'size unknown') }))
        tick.addEventListener('change', () => {
          kept[i] = tick.checked
          row.classList.toggle('gone', !tick.checked)
          this.renderPlan()
        })
        return [el('li', '', row)]
      })
      const list = rows.length ? el('ul', 'tracks', ...rows) : el('p', 'note muted', 'None in the file')
      section.append(el('h3', '', title), list)
    }
    return section
  }

  private renderPlan(): void {
    const plan = planOf(this.groups)
    this.silent.hidden = !plan.silent
    this.result.hidden = this.reading || !this.groups.length
    this.result.replaceChildren(factList(this.facts(plan)))
    this.submit.disabled = !plan.files.length || this.starting
    const tracks = plan.tracks === 1 ? '1 track' : `${plan.tracks} tracks`
    const go = this.many ? `Make ${newFiles(plan.files.length)}` : `Remove ${tracks}`
    this.submit.textContent = plan.files.length ? go : this.reading ? 'Remove' : 'Nothing to remove'
  }

  private facts({ files, before, after, unsure }: Plan): [string, string][] {
    const { many, room } = this
    const label = many ? ['New files', 'Originals'] : ['New file', 'Original']
    const stays: [string, string] = [label[1], many ? 'All stay as they are' : 'Stays as it is']
    if (!files.length) return [[label[0], 'None'], stays]
    const one = room ? `${room.name}, in the same folder` : 'In the same folder'
    const about = `about ${formatSize(Math.round(after))}${unsure ? ' or less' : ''}`
    const free = room?.free == null ? '' : `, ${after > room.free ? 'only ' : ''}${formatSize(room.free)} free`
    return [
      [label[0], many ? `${newFiles(files.length)} beside the old ones` : one],
      ['Size', `${formatSize(before)} → ${about}`],
      ['Disk space', `${about[0].toUpperCase()}${about.slice(1)} needed${free}`],
      stays,
    ]
  }

  private async start(): Promise<void> {
    const { files } = planOf(this.groups)
    if (!files.length || this.starting) return
    const chosen = files.map(({ entry: { key, size, mtime }, without }) => ({ key, size, mtime, options: { without } }))
    let started = false
    this.starting = true
    this.renderPlan()
    await attempt(this.error, async () => {
      await invoke('run_tool', { id: REMOVE_TRACKS, files: chosen })
      started = true
    })
    this.starting = false
    this.renderPlan()
    if (!started) return
    this.hide()
    this.onStarted()
  }
}
