import { invoke } from '@tauri-apps/api/core'
import { newFiles } from '../outcome'
import { attempt, button, el, factList, find } from '../shared/dom'
import { formatSize } from '../shared/format'
import { icon } from '../shared/icons'
import type { Entry } from '../shared/types'
import { readTracks } from './detail'
import { trackText } from './details'
import { isText, languages, trackLine } from './stream'
import {
  abilities, changeOf, chosen, groupFiles, isMatroska, planOf, setDefault, settled, type Plan, type TrackGroup, type VideoFile,
} from './tracks'

export const EDIT_TRACKS = 'tool:edit-tracks'

/** How many files are read at once: more of them would only wait for the disk. */
const AT_ONCE = 4

/** What can be done with the files. */
interface Room {
  /** The name of the first new one. */
  name: string
  /** The space beside them. */
  free?: number
  /** The keys of those that can be changed themselves. */
  editable: string[]
  /** The program with which others could be too. */
  wanted?: string
}

const TEMPLATE = `
  <h2>Edit tracks</h2>
  <p class="what"></p>
  <p class="muted">Ticked tracks stay. The pencil changes a name, a language or marks. The picture and sound aren't re-encoded.</p>
  <form>
    <div class="groups"></div>
    <p class="notice silent" hidden>No audio track is left: the new file would have no sound.</p>
    <div class="result"></div>
    <p class="hint muted" hidden></p>
    <p class="error" hidden></p>
    <p class="dialog-buttons"><button type="submit" class="primary"></button></p>
  </form>
`

function checkbox(checked: boolean): HTMLInputElement {
  const box = el('input')
  box.type = 'checkbox'
  box.checked = checked
  return box
}

/** The dialog that leaves tracks out of a video or changes their names and marks, also in all the videos of a folder. */
export class EditTracksDialog {
  readonly element = el('section', 'dialog tracks-dialog')
  private readonly what: HTMLElement
  private readonly list: HTMLElement
  private readonly silent: HTMLElement
  private readonly result: HTMLElement
  private readonly hint: HTMLElement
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

  /** `onStarted` hears that the files are being worked on. */
  constructor(onStarted: () => void) {
    this.onStarted = onStarted
    this.element.hidden = true
    this.element.setAttribute('role', 'dialog')
    this.element.setAttribute('aria-label', 'Edit tracks')
    this.element.innerHTML = TEMPLATE
    this.what = find(this.element, '.what')
    this.list = find(this.element, '.groups')
    this.silent = find(this.element, '.silent')
    this.result = find(this.element, '.result')
    this.hint = find(this.element, '.hint')
    this.error = find(this.element, '.error')
    this.submit = find<HTMLButtonElement>(this.element, '.primary')
    this.submit.after(button('cancel', ['Cancel'], () => this.hide()))
    this.element.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') this.hide()
    })
    // On a tick it would start the work too.
    this.list.addEventListener('keydown', (event) => {
      if (event.key === 'Enter' && event.target instanceof HTMLInputElement) event.preventDefault()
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
    const room = invoke<Room>('room_beside', { id: EDIT_TRACKS, keys: entries.map(({ key }) => key) }).catch(() => null)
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

  /** The tracks of a group, each with a tick and a pencil. */
  private section(group: TrackGroup, number: number): HTMLElement {
    const { files, tracks } = group
    // A track that is the default one now takes the mark off another.
    const updates: (() => void)[] = []
    const changed = (): void => {
      for (const update of updates) update()
      this.renderPlan()
    }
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
        const [row, update] = this.row(group, i, changed)
        updates.push(update)
        return [row]
      })
      const list = rows.length ? el('ul', 'tracks', ...rows) : el('p', 'note muted', 'None in the file')
      section.append(el('h3', '', title), list)
    }
    return section
  }

  /** A track with its tick and what its pencil opens, and what brings it up to date. */
  private row(group: TrackGroup, i: number, changed: () => void): [HTMLElement, () => void] {
    const { files, tracks, choices } = group
    const [track, choice] = [tracks[i], choices[i]]
    const can = abilities(files[0].entry.name, track)
    const tick = checkbox(choice.kept)
    const label = el('label', '', tick)
    const pencil = button('quiet icon-only', [icon('pencil')], () => open(Boolean(editor.hidden)))
    const name = el('input')
    name.type = 'text'
    name.value = choice.name
    name.placeholder = 'No name'
    const spoken = el('select')
    for (const [code, title] of languages(choice.language)) spoken.add(new Option(title, code, false, code === choice.language))
    const isDefault = checkbox(choice.default)
    const forced = checkbox(choice.forced)
    const editor = el(
      'div', 'track-editor',
      el('label', 'field', el('span', 'note muted', 'Name'), name),
      ...(can.language ? [el('label', 'field', el('span', 'note muted', 'Language'), spoken)] : []),
      ...(can.default ? [el('div', 'track-marks', el('label', '', isDefault, 'Default'), ...(can.forced ? [el('label', '', forced, 'Forced')] : []))] : []),
    )
    const open = (on: boolean): void => {
      editor.hidden = !on
      pencil.setAttribute('aria-expanded', String(on))
      ;(on ? name : pencil).focus()
    }
    editor.hidden = true
    pencil.setAttribute('aria-expanded', 'false')
    const update = (): void => {
      const now = settled(group)[i]
      const line = trackLine(chosen(track, now))
      const isChanged = now.kept && !!changeOf(track, now)
      const marks = isChanged ? [...line.marks, 'Changed'] : line.marks
      const size = line.size ?? (isText(track) ? 'under 1 MB' : 'size unknown')
      // The tick stays where it is, or it would lose the focus.
      while (tick.nextSibling) tick.nextSibling.remove()
      label.append(...trackText({ ...line, marks, size }))
      pencil.setAttribute('aria-label', `Edit ${[line.name, line.kind, now.name.trim()].filter(Boolean).join(', ')}`)
      label.classList.toggle('gone', !choice.kept)
      label.classList.toggle('changed', isChanged)
      pencil.hidden = !choice.kept || !can.name
      if (pencil.hidden) editor.hidden = true
      // Where one has to be, the last one can't be unticked.
      isDefault.checked = now.default
    }
    tick.addEventListener('change', () => {
      choice.kept = tick.checked
      changed()
    })
    name.addEventListener('input', () => {
      choice.name = name.value
      changed()
    })
    spoken.addEventListener('change', () => {
      choice.language = spoken.value
      changed()
    })
    isDefault.addEventListener('change', () => {
      setDefault(group, i, isDefault.checked)
      changed()
    })
    forced.addEventListener('change', () => {
      choice.forced = forced.checked
      changed()
    })
    editor.addEventListener('keydown', (event) => {
      // Enter would start the work, and Escape throw the whole choice away.
      if (event.key !== 'Escape' && !(event.key === 'Enter' && event.target instanceof HTMLInputElement)) return
      event.preventDefault()
      event.stopPropagation()
      open(false)
    })
    update()
    return [el('li', '', el('div', 'track-row', label, pencil), editor), update]
  }

  private renderPlan(): void {
    const plan = planOf(this.groups, this.room?.editable)
    this.silent.hidden = !plan.silent
    this.result.hidden = this.reading || !this.groups.length
    this.result.replaceChildren(factList(this.facts(plan)))
    this.submit.disabled = !plan.files.length || this.starting
    const made = plan.files.length - plan.edited
    const go = !made ? 'Save changes' : this.many ? `Make ${newFiles(made)}${plan.edited ? `, change ${plan.edited}` : ''}` : 'Make a new file'
    this.submit.textContent = plan.files.length || this.reading ? go : 'Nothing to change'
    // Only where the new file would be for the names alone.
    const { wanted } = this.room ?? {}
    this.hint.hidden = !wanted || !plan.files.some(({ entry, without, inFile }) => !inFile && !without.length && isMatroska(entry.name))
    this.hint.textContent = `With ${wanted} in System > Programs, names and marks in an MKV are changed without a new file.`
  }

  private facts({ files, edited, before, after, unsure }: Plan): [string, string][] {
    const { many, room } = this
    const label = many ? ['New files', 'Originals'] : ['New file', 'Original']
    const stays: [string, string] = [label[1], many ? 'All stay as they are' : 'Stays as it is']
    if (!files.length) return [[label[0], 'None'], stays]
    const made = files.length - edited
    if (!made) {
      const changed = !many ? 'this file is changed itself, within seconds' : edited === 1 ? '1 file is changed itself' : `${edited} files are changed themselves`
      return [
        [label[0], `None: ${changed}`],
        ['Size', 'Stays the same'],
        ['Disk space', 'Nothing needed'],
        [label[1], many ? 'Keep their picture and sound as they are' : 'Keeps its picture and sound as they are'],
      ]
    }
    const others = edited ? `; ${edited === 1 ? '1 other file is changed itself' : `${edited} other files are changed themselves`}` : ''
    if (edited) stays[1] = 'Stay as they are where a new file is made'
    const one = room ? `${room.name}, in the same folder` : 'In the same folder'
    const about = `about ${formatSize(Math.round(after))}${unsure ? ' or less' : ''}`
    const free = room?.free == null ? '' : `, ${after > room.free ? 'only ' : ''}${formatSize(room.free)} free`
    return [
      [label[0], many ? `${newFiles(made)} beside the old ones${others}` : one],
      ['Size', `${formatSize(before)} → ${about}`],
      ['Disk space', `${about[0].toUpperCase()}${about.slice(1)} needed${free}`],
      stays,
    ]
  }

  private async start(): Promise<void> {
    const { files } = planOf(this.groups, this.room?.editable)
    if (!files.length || this.starting) return
    const tasks = files.map(({ entry: { key, size, mtime }, ...options }) => ({ key, size, mtime, options }))
    let started = false
    this.starting = true
    this.renderPlan()
    await attempt(this.error, async () => {
      await invoke('run_tool', { id: EDIT_TRACKS, files: tasks })
      started = true
    })
    this.starting = false
    this.renderPlan()
    if (!started) return
    this.hide()
    this.onStarted()
  }
}
