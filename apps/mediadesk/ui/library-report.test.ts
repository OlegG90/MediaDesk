import { describe, expect, it } from 'vitest'
import { brief, done, place, remains, steps, summary, type Group, type Progress, type Report } from './library-report'

const group = (weight: Group['weight'], count: number): Group => ({
  kind: 'missing',
  label: '',
  what: '',
  weight,
  parts: [{ what: '', fix: null, findings: Array.from({ length: count }, () => ({ name: '', path: '', text: '', ticked: false, changes: [] })) }],
})
const report: Report = { books: 1240, files: 1529, damage: null, changed: false, stopped: false, brokenOff: null, groups: [] }

describe('summary', () => {
  it('says what was checked and how much was found', () => {
    expect(summary({ ...report, groups: [group('error', 3), group('error', 2), group('warning', 1)] })).toBe(
      'The check changed nothing. 1,240 books and 1,529 files were checked; the database is whole. 5 errors and 1 warning.',
    )
    expect(summary(report)).toContain('Nothing wrong was found.')
  })

  it('doesn’t call a part of a check all of it', () => {
    expect(summary({ ...report, stopped: true })).toContain('so far')
    expect(summary({ ...report, damage: 'malformed' })).toContain('the database isn’t whole')
  })
})

describe('brief', () => {
  const outcome = { report, snapshots: [], since: null, changes: [], isAnother: false, canKeep: true, kept: null, ignored: [], canIgnore: true, fixes: [], hasBin: true, fixed: null }

  it('says all that matters of a check', () => {
    expect(brief(outcome)).toBe('nothing wrong')
    expect(brief({ ...outcome, report: { ...report, stopped: true } })).toBe('the check was stopped; nothing wrong so far')
    expect(brief({ ...outcome, report: { ...report, damage: 'x' }, changes: [group('error', 2), group(null, 1)] })).toBe(
      'the database isn’t whole; nothing wrong; 2 files gone since the snapshot',
    )
  })
})

describe('remains', () => {
  it('reminds of a snapshot after a change', () => {
    const outcome = { report: { ...report, groups: [group('warning', 2)] }, snapshots: [], since: null, changes: [], isAnother: false, canKeep: true, kept: null, ignored: [], canIgnore: true, fixes: [], hasBin: true }
    const fixed = { kind: 'traces', fix: 'delete' as const, done: 1, left: [], stopped: false }
    expect(remains({ ...outcome, fixed })).toBe('Left: 2 warnings. Save a snapshot when you are done, or the next check calls these files changed.')
    expect(remains({ ...outcome, report, fixed: { ...fixed, done: 0 } })).toBe('Nothing wrong is left.')
  })
})

describe('steps', () => {
  const start: Progress = { records: null, disk: null, reading: '', read: 0, files: 0, bytes: 0, allBytes: 0, comparing: false }
  const states = (progress: Progress): string[] => steps(progress).map(({ state }) => state)

  it('follows the check', () => {
    expect(states(start)).toEqual(['now', 'later', 'later', 'later'])
    expect(states({ ...start, records: [3, 4] })).toEqual(['done', 'now', 'later', 'later'])
    const reading: Progress = { ...start, records: [3, 4], disk: [5, 3], read: 1, files: 4, reading: 'A/B (1)/c.epub', bytes: 1, allBytes: 4 }
    expect(states(reading)).toEqual(['done', 'done', 'now', 'later'])
    expect(steps(reading)[2].note).toBe('1 of 4 · A › B (1) › c.epub')
    expect(done(reading)).toBe(0.25)
    expect(states({ ...reading, comparing: true })).toEqual(['done', 'done', 'done', 'now'])
  })

  it('has no progress in a library without files', () => expect(done(start)).toBe(0))
})

describe('place', () => {
  it('shows a path', () => expect(place('A/B (1)/c.epub')).toBe('A › B (1) › c.epub'))
})
