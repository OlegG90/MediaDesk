import { formatSize } from './shared/format'

/** How far the tools are, or what came of them. */
export type Progress =
  | { state: 'idle' }
  | { state: 'running'; doing: string; name: string; at: number; total: number; percent: number }
  | { state: 'over'; made: string[]; saved: number; notes: string[]; stopped: boolean; replaceable: number }

/** `1 new file`, `2 new files`. */
export const newFiles = (count: number): string => (count === 1 ? '1 new file' : `${count} new files`)

/** What came of the tools, in a sentence. */
export function outcome({ made, saved, stopped }: Extract<Progress, { state: 'over' }>): string {
  if (stopped) {
    if (!made.length) return 'Stopped. No new file was made'
    return `Stopped. ${newFiles(made.length)} made before that ${made.length === 1 ? 'stays' : 'stay'}`
  }
  if (!made.length) return 'No new file was made'
  const smaller = saved ? `, ${formatSize(saved)} smaller` : ''
  if (made.length === 1) return `${made[0]} is ready${smaller}`
  return `${newFiles(made.length)} are ready${smaller}${smaller && ' together'}`
}
