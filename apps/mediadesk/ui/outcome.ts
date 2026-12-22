import { formatSize } from './shared/format'

/** How far the tools are, or what came of them. */
export type Progress =
  | { state: 'idle' }
  | { state: 'running'; doing: string; name: string; at: number; total: number; percent: number; left?: number }
  | { state: 'over'; made: string[]; edited: string[]; saved: number; notes: string[]; stopped: boolean; replaceable: number }

/** How long the rest takes, in as much detail as such a guess is good for. */
export function timeLeft(secs: number): string {
  const minutes = Math.round(secs / 60)
  if (secs < 60) return 'less than a minute left'
  if (minutes < 60) return `about ${minutes} min left`
  const tens = Math.round(minutes / 10)
  const [hours, rest] = [Math.floor(tens / 6), (tens % 6) * 10]
  return `about ${hours} h${rest ? ` ${rest} min` : ''} left`
}

/** `1 new file`, `2 new files`. */
export const newFiles = (count: number): string => (count === 1 ? '1 new file' : `${count} new files`)

/** What came of the tools, in a sentence. */
export function outcome({ made, edited, saved, stopped }: Extract<Progress, { state: 'over' }>): string {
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
  const smaller = saved ? `, ${formatSize(saved)} smaller` : ''
  if (made.length === 1) return `${made[0]} is ready${smaller}`
  return `${newFiles(made.length)} are ready${smaller}${smaller && ' together'}`
}
