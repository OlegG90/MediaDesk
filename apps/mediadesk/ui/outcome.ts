import { books } from './media/findings'
import { formatSize } from './shared/format'

/** A file of the runs, and what came of it or is yet to. */
export type FileRun = {
  key: string
  name: string
  size: number
  took?: number | null
  why?: string | null
  /** Its new file can take its place now. */
  replaceable: boolean
  /** Its new file has taken its place. */
  replaced: boolean
} & (
  | { state: 'waiting' | 'edited' | 'failed' | 'stopped' }
  | { state: 'running'; percent: number; left?: number | null }
  | { state: 'made'; new_size: number }
)

/** How far the tools are, or what came of them. */
export type Progress =
  | { state: 'idle' }
  | { state: 'running'; doing: string; name: string; at: number; total: number; percent: number; left?: number | null; files: FileRun[] }
  | { state: 'over'; made: string[]; edited: string[]; repaired: boolean; saved: number; notes: string[]; stopped: boolean; files: FileRun[] }

/** `48 min`, `1 h 5 min`. */
function hoursAndMinutes(minutes: number): string {
  const [hours, rest] = [Math.floor(minutes / 60), minutes % 60]
  return [hours && `${hours} h`, rest && `${rest} min`].filter(Boolean).join(' ')
}

/** How long the rest takes, in as much detail as such a guess is good for. */
export function timeLeft(secs: number): string {
  const minutes = Math.round(secs / 60)
  if (secs < 60) return 'less than a minute left'
  return `about ${hoursAndMinutes(minutes < 60 ? minutes : Math.round(minutes / 10) * 10)} left`
}

/** How long a file took, e.g. `48 min` or `1 h 5 min`. */
function timeTaken(secs: number): string {
  return secs < 60 ? 'less than a minute' : hoursAndMinutes(Math.round(secs / 60))
}

/** What there is to say of a file while the tools run and after. */
export function fileNote(file: FileRun): string {
  if (file.why) return file.why
  if (file.replaced) return 'original deleted'
  if (file.state === 'running') return [`${file.percent}%`, file.left != null && timeLeft(file.left)].filter(Boolean).join(' · ')
  if (file.state === 'made') return file.took == null ? 'ready' : `took ${timeTaken(file.took)}`
  return { waiting: 'waiting', edited: 'changed', failed: 'not done', stopped: 'stopped' }[file.state]
}

/** The size of a file, and of the new one if there is one. */
export function fileSize(file: FileRun): string {
  if (file.state !== 'made') return formatSize(file.size)
  const less = file.size ? Math.round((1 - file.new_size / file.size) * 100) : 0
  return `${formatSize(file.size)} → ${formatSize(file.new_size)}${less > 0 ? `, −${less}%` : ''}`
}

/** What is there to say of the originals once the tools are done. */
export function originalsNote({ made, edited, stopped, files }: Extract<Progress, { state: 'over' }>): string {
  const gone = files.filter(({ replaced }) => replaced).length
  const left = made.length - gone
  if (gone && left) return left === 1 ? '1 original is still there.' : `${left} originals are still there.`
  if (gone) return gone === 1 ? 'The original is deleted.' : 'The originals are deleted.'
  if (edited.length) return made.length && !stopped ? 'The originals of the new files are still there.' : ''
  return stopped || !made.length ? 'The originals are as they were.' : 'The originals are still there.'
}

/** `1 new file`, `2 new files`. */
export const newFiles = (count: number): string => (count === 1 ? '1 new file' : `${count} new files`)

/** What came of the tools, in a sentence. */
export function outcome({ made, edited, repaired, saved, stopped }: Extract<Progress, { state: 'over' }>): string {
  const changed = edited.length === 1 ? edited[0] : `${edited.length} files`
  if (edited.length) {
    const ready = made.length ? `, ${newFiles(made.length)} ${made.length === 1 ? 'is' : 'are'} ready` : ''
    return `${stopped ? 'Stopped. ' : ''}${changed} ${edited.length === 1 ? 'is' : 'are'} changed${ready}`
  }
  if (stopped) {
    if (!made.length) return 'Stopped. Nothing was changed'
    return `Stopped. ${newFiles(made.length)} made before that ${made.length === 1 ? 'stays' : 'stay'}`
  }
  if (!made.length) return 'Nothing was changed'
  if (repaired) return made.length === 1 ? `${made[0]} is repaired` : `${books(made.length)} are repaired`
  const smaller = saved ? `, ${formatSize(saved)} smaller` : ''
  if (made.length === 1) return `${made[0]} is ready${smaller}`
  return `${newFiles(made.length)} are ready${smaller}${smaller && ' together'}`
}
