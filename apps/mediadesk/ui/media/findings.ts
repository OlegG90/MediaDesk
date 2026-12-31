import type { Entry } from '../shared/types'

/** One thing that is wrong with a file. */
export interface Finding {
  text: string
  /** What in the file it is about. */
  place: string
  weight: 'error' | 'warning'
  /** What can be done: a new file without it, the tags, or nothing. */
  remedy: 'repair' | 'tags' | 'none'
}

/** A file as the check saw it. */
export interface Checked {
  /** The worst first. */
  findings: Finding[]
  /** DRM keeps it from being checked. */
  protected: boolean
  size: number
  mtime: number
}

/** A file with what the check says of it, or why it couldn't be read. */
export type Result = { entry: Entry } & ({ checked: Checked } | { failed: string })

const count = (n: number, one: string, many = `${one}s`): string => `${n} ${n === 1 ? one : many}`

/** `7 books`. */
export const books = (n: number): string => count(n, 'book')

const of = (result: Result, weight: Finding['weight']): number =>
  'checked' in result ? result.checked.findings.filter((finding) => finding.weight === weight).length : 0

export const isRepairable = (result: Result): boolean =>
  'checked' in result && result.checked.findings.some(({ remedy }) => remedy === 'repair')

/** Whether there is nothing to say of the file. */
export const isFine = (result: Result): boolean =>
  'checked' in result && !result.checked.protected && !result.checked.findings.length

/** What a row says of its file: `2 errors`, `1 warning`, and how it is meant. */
export function verdict(result: Result): { text: string; tone: 'error' | 'warn' | 'muted' } {
  if ('failed' in result) return { text: 'couldn’t be read', tone: 'error' }
  if (result.checked.protected) return { text: 'protected', tone: 'muted' }
  const [errors, warnings] = [of(result, 'error'), of(result, 'warning')]
  const text = [errors && count(errors, 'error'), warnings && count(warnings, 'warning')].filter(Boolean).join(', ')
  return { text, tone: errors ? 'error' : 'warn' }
}

const collator = new Intl.Collator(undefined, { numeric: true })

/** The worst first: those with more errors, then with more warnings, then by name. */
export function compare(a: Result, b: Result): number {
  const rank = (result: Result): number => ('failed' in result ? 1 : 0)
  return (
    of(b, 'error') - of(a, 'error') || of(b, 'warning') - of(a, 'warning') || rank(b) - rank(a) ||
    collator.compare(a.entry.name, b.entry.name)
  )
}

/** How many files are fine, and what the others have; `edited` once tags were written. */
export function summary(results: Result[], edited = false): string {
  const fine = results.filter(isFine).length
  if (fine === results.length) return fine === 1 ? 'Nothing is wrong with it.' : `Nothing was found: all ${fine} are fine.`
  const errors = results.filter((result) => of(result, 'error')).length
  const warnings = results.filter((result) => !of(result, 'error') && of(result, 'warning')).length
  const closed = results.filter((result) => 'checked' in result && result.checked.protected).length
  const failed = results.filter((result) => 'failed' in result).length
  const parts = [
    fine && `${fine} ${fine === 1 ? 'is' : 'are'} fine`,
    errors && `${errors} ${errors === 1 ? 'has' : 'have'} errors`,
    warnings && `${warnings} ${warnings === 1 ? 'has' : 'have'} only warnings`,
    closed && `${closed} ${closed === 1 ? 'is' : 'are'} protected with DRM and can’t be checked`,
    failed && `${failed} couldn’t be read`,
  ]
  return `${edited ? 'Tags were saved.' : 'Nothing was changed.'} ${parts.filter(Boolean).join(', ')}.`
}
