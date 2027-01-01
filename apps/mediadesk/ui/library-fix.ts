import type { Fix, Fixed } from './library-report'
import { count } from './shared/format'

/** What is said of each fix: on its button, before it and after it. */
export const WORDS: Record<Fix, { act: string; title: (files: string) => string; go: (files: string) => string; what: string; did: (files: string, many: boolean) => string }> = {
  repair: {
    act: 'Repair',
    title: (files) => `Repair ${files}`,
    go: (files) => `Repair ${files}`,
    what: 'What is wrong is put right inside these files. The text of the books stays as it is, and so does Calibre’s database.',
    did: (files, many) => `${files} ${many ? 'were' : 'was'} repaired`,
  },
  cover: {
    act: 'Put the cover in',
    title: (files) => `Put the cover into ${files}`,
    go: (files) => `Put into ${files}`,
    what: 'The cover that Calibre keeps beside each book is put inside it. Nothing else in the book changes, and Calibre’s database stays as it is.',
    did: (files, many) => `${files} ${many ? 'have their' : 'has its'} cover inside now`,
  },
  gaps: {
    act: 'Take out the gaps',
    title: (files) => `Take the gaps out of ${files}`,
    go: (files) => `Change ${files}`,
    what: 'What names the missing pictures is taken out of the text, so that no reader shows an empty frame. The words stay. The pictures can’t be brought back this way.',
    did: (files, many) => `${files} no longer ${many ? 'name' : 'names'} pictures that aren’t there`,
  },
  delete: {
    act: 'Delete',
    title: (files) => `Delete ${files}`,
    go: (files) => `Delete ${files}`,
    what: 'These are deleted from the library’s folder. Calibre’s database stays as it is.',
    did: (files, many) => `${files} ${many ? 'were' : 'was'} deleted`,
  },
  tags: {
    act: 'Write Calibre’s into the files',
    title: (files) => `Write Calibre’s title and authors into ${files}`,
    go: (files) => `Write into ${files}`,
    what: 'Only the title and the authors inside these files change. Calibre’s database stays as it is.',
    did: (files, many) => `${files} ${many ? 'have' : 'has'} Calibre’s title and authors now`,
  },
}

/** `3 files`; a folder is counted as one where folders are what is deleted. */
export const things = (kind: string, many: number): string => count(many, kind === 'empty' ? 'folder' : 'file')

/** The label of the button for the ticked ones: `Delete (3)…`. */
export const label = (fix: Fix, ticked: number): string => `${WORDS[fix].act}${ticked ? ` (${ticked.toLocaleString('en')})` : ''}…`

/** What becomes of the files as they are. */
export function fate(fix: Fix, hasBin: boolean): string {
  const files = fix === 'delete' ? 'They' : 'The files as they are now'
  return hasBin
    ? `${files} go to the Recycle Bin. A syncing program carries the change to your other devices.`
    : `There is no Recycle Bin where this library is: ${files.toLowerCase()} ${fix === 'delete' ? 'are' : 'will be'} gone for good.`
}

/** What is said after a fix. */
export function outcome({ kind, fix, done, left, stopped }: Fixed, hasBin: boolean): string {
  const old = hasBin ? (fix === 'delete' ? ', and can be had back from the Recycle Bin' : `; the old ${done > 1 ? 'ones are' : 'one is'} in the Recycle Bin`) : ''
  const said = [done ? `${WORDS[fix].did(things(kind, done), done > 1)}${old}.` : 'Nothing was changed.']
  if (stopped) said.push('It was stopped before the rest.')
  if (left.length) said.push(`${left.length.toLocaleString('en')} ${left.length > 1 ? 'were' : 'was'} left alone:`)
  return said.join(' ')
}
