import { newFiles } from '../outcome'
import { button, el, factList, find } from '../shared/dom'
import { formatSize } from '../shared/format'
import { icon } from '../shared/icons'
import type { Entry } from '../shared/types'
import { trackText } from './details'
import { isText, languages, trackLine } from './stream'
import { leftOut } from './subject'
import { ToolDialog } from './tool-dialog'
import {
  abilities, changeOf, chosen, groupFiles, isMatroska, planOf, setDefault, settled, type Plan, type TrackGroup, type VideoFile,
} from './tracks'

export const EDIT_TRACKS = 'tool:edit-tracks'

function checkbox(checked: boolean): HTMLInputElement {
  const box = el('input')
  box.type = 'checkbox'
  box.checked = checked
  return box
}

/** The dialog that leaves tracks out of a video or changes their names and marks, also in all the videos of a folder. */
export class EditTracksDialog extends ToolDialog {
  private readonly silent: HTMLElement
  private readonly hint: HTMLElement
  private groups: TrackGroup[] = []

  constructor(onStarted: () => void) {
    super({
      id: EDIT_TRACKS,
      title: 'Edit tracks',
      className: 'tracks-dialog',
      note: "Ticked tracks stay. The pencil changes a name, a language or marks. The picture and sound aren't re-encoded.",
      more: '<p class="notice silent" hidden>No audio track is left: the new file would have no sound.</p>',
    }, onStarted)
    this.silent = find(this.element, '.silent')
    this.hint = find(this.element, '.hint')
  }

  protected take(files: VideoFile[]): HTMLElement[] {
    this.groups = groupFiles(files)
    return this.groups.map((group, i) => this.section(group, i))
  }

  protected tasks(): { entry: Entry; options: object }[] {
    return planOf(this.groups, this.room?.editable).files.map(({ entry, ...options }) => ({ entry, options }))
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

  protected renderPlan(): void {
    const plan = planOf(this.groups, this.room?.editable)
    this.silent.hidden = !plan.silent
    this.result.hidden = this.reading || !this.groups.length
    this.result.replaceChildren(factList([...leftOut(this.others), ...this.facts(plan)]))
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
}
