import { newFiles } from '../outcome'
import { el, factList, find } from '../shared/dom'
import { formatSize } from '../shared/format'
import type { Entry } from '../shared/types'
import { firstChoice, planOf, resolutions, soundChoices, type Choice, type Job, type Left, type Plan } from './converting'
import { leftOut } from './subject'
import { ToolDialog } from './tool-dialog'
import type { VideoFile } from './tracks'

export const CONVERT = 'tool:convert'

/** One of the values to choose from: what it is called, and what speaks for it. */
type Option<T> = [value: T, label: string, note?: string]

/** The dialog that makes smaller files of videos. */
export class ConvertDialog extends ToolDialog {
  private files: VideoFile[] = []
  private choice: Choice = firstChoice([])
  private hasHeavy = false
  private readonly about: HTMLElement

  constructor(onStarted: () => void) {
    super({ id: CONVERT, title: 'Convert to a smaller file', className: 'convert-dialog', note: '' }, onStarted)
    this.about = find(this.element, '.about')
  }

  protected take(files: VideoFile[]): HTMLElement[] {
    this.files = files
    this.choice = firstChoice(files)
    const sound = soundChoices(files)
    this.hasHeavy = !!sound
    // Where nothing can be converted there is nothing to choose.
    if (planOf(files, this.choice).left.filter(({ hardly }) => !hardly).length === files.length) return []
    const sizes = resolutions(files).map(({ lines, note }): Option<Choice['lines']> => [lines, lines ? `${lines}p` : 'Same', note])
    return [
      this.row('Resolution', 'lines', sizes),
      this.row('Format', 'codec', [
        ['hevc', 'HEVC', 'Smaller; for newer players'],
        ['h264', 'H.264', 'Bigger; plays everywhere'],
      ]),
      this.row('Quality', 'quality', [
        ['small', 'Smaller file'],
        ['even', 'Balanced'],
        ['fine', 'Better picture'],
      ]),
      ...(sound ? [this.row('Sound', 'compress', [[true, sound.compress, sound.to], [false, 'Keep as it is', sound.keep]])] : []),
      this.row('Made by', 'chip', [
        [false, 'Processor', 'Slower; better picture, smaller file'],
        [true, 'Graphics chip', 'Several times faster; loses fine detail'],
      ]),
    ]
  }

  /** The values of one part of the choice side by side. */
  private row<K extends keyof Choice>(title: string, key: K, options: Option<Choice[K]>[]): HTMLElement {
    const segments = options.map(([value, label, note]) => {
      const radio = el('input')
      radio.type = 'radio'
      radio.name = `convert-${key}`
      radio.checked = this.choice[key] === value
      radio.addEventListener('change', () => {
        this.choice[key] = value
        this.renderPlan()
      })
      return el('label', 'segment', radio, el('span', '', label), ...(note ? [el('small', 'muted', note)] : []))
    })
    return el('fieldset', '', el('legend', '', title), el('div', 'segments', ...segments))
  }

  protected tasks(): { entry: Entry; options: object }[] {
    return planOf(this.files, this.choice).jobs.map(({ file, options }) => ({ entry: file.entry, options }))
  }

  protected renderPlan(): void {
    const plan = planOf(this.files, this.choice)
    const made = plan.jobs.length
    this.about.hidden = !this.reading && !this.list.querySelector('fieldset')
    this.about.textContent =
      this.hasHeavy && this.choice.compress
        ? 'The picture and the heavy sound are made anew. The other tracks, subtitles and chapters stay as they are.'
        : 'Only the picture is made anew. All sound tracks, subtitles and chapters stay as they are.'
    this.result.hidden = this.reading || !this.files.length
    this.result.replaceChildren(factList(this.many ? this.factsOfMany(plan) : this.factsOfOne(plan)))
    this.submit.disabled = !made || this.starting
    this.submit.textContent = this.many && made ? `Make ${newFiles(made)}` : 'Make a new file'
  }

  private factsOfOne({ jobs: [job], left: [left], before, after, room }: Plan): [string, string][] {
    if (!job) {
      const size = left?.file.entry.size ?? 0
      const stays: [string, string] = ['Original', 'Stays as it is']
      if (left?.hardly) return [['Size', `${formatSize(size)} → hardly smaller. Choose a lower resolution or quality.`], stays]
      return [['New', `None: ${left?.why}`], stays]
    }
    return [
      ['Picture', change(job)],
      ['New', `${this.room?.name ?? 'In the same folder'}, kept only if it is smaller`],
      ['Size', `${formatSize(before)} → about ${rounded(after)}`],
      ['Disk space', this.space(room)],
      ['Original', 'Not touched. You decide at the end whether to delete it.'],
    ]
  }

  private factsOfMany({ jobs, left, before, after, room }: Plan): [string, string][] {
    const all: [string, string][] = [
      ...grouped(jobs, change, ({ file }) => file),
      ...grouped(left, ({ why }: Left) => `Left as it is: ${why}`, ({ file }) => file),
      ...leftOut(this.others),
    ]
    if (!jobs.length) {
      const hint: [string, string][] = left.some(({ hardly }) => hardly) ? [['New', 'None. Choose another resolution or quality.']] : [['New', 'None']]
      return [...all, ...hint, ['Originals', 'All stay as they are']]
    }
    return [
      ...all,
      ['New', `${newFiles(jobs.length)} beside the old ones, each kept only if smaller`],
      ['Size', `${formatSize(before)} → about ${rounded(after)}`],
      ['Disk space', this.space(room)],
      ['Originals', 'Not touched. You decide at the end whether to delete them.'],
    ]
  }

  private space(needed: number): string {
    const free = this.room?.free
    const there = free == null ? '' : `, ${needed > free ? 'only ' : ''}${formatSize(free)} free`
    return `About ${rounded(needed)} needed while it works${there}`
  }
}

const change = ({ from, to }: Job): string => (from === to ? `${from}, stays so` : `${from} → ${to}`)

/** The files of which the same is to be said, one line for them all. */
function grouped<T>(all: T[], say: (one: T) => string, fileOf: (one: T) => VideoFile): [string, string][] {
  const names = new Map<string, string[]>()
  for (const one of all) names.set(say(one), [...(names.get(say(one)) ?? []), fileOf(one).entry.name])
  return [...names].map(([text, files]) => [files.length === 1 ? files[0] : `${files.length} files`, text])
}

/** An estimate, with no more figures than it is good for. */
function rounded(bytes: number): string {
  const step = 10 ** Math.max(0, Math.floor(Math.log10(Math.max(1, bytes / 1024 ** 2))) - 1) * 1024 ** 2
  return bytes < step * 10 ? formatSize(Math.round(bytes)) : formatSize(Math.round(bytes / step) * step)
}
