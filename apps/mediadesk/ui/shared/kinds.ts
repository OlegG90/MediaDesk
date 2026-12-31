import type { Action, FileKind } from './types'

/** The kinds of media, as the window names them. */
export const KINDS: [FileKind, string][] = [['video', 'Video'], ['audio', 'Audio'], ['subtitles', 'Subtitles'], ['book', 'Books']]

/** Those and what isn't media. */
export const ALL_KINDS: [FileKind, string][] = [...KINDS, ['other', 'Other files']]

/** Whether the action is in the menu of files of this kind. */
export const isFor = ({ kinds }: Action, kind: FileKind): boolean => !kinds?.length || kinds.includes(kind)

/** The files an action is for, in words. */
export const kindsOf = ({ kinds }: Action): string[] =>
  kinds?.length ? ALL_KINDS.filter(([kind]) => kinds.includes(kind)).map(([, label]) => label) : ['Any file']
