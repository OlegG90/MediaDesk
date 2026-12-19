/** The templates files are named by, one for each group of files. */
export interface NameTemplates {
  film: string
  episode: string
  audio: string
}

/** Each group with what its template may have. */
export const GROUPS: { key: keyof NameTemplates; label: string; fields: string }[] = [
  { key: 'film', label: 'Films', fields: '{n} title, {y} year' },
  { key: 'episode', label: 'Episodes', fields: '{n} title, {y} year, {s00e00} episode number, {t} episode name' },
  { key: 'audio', label: 'Audio', fields: '{artist}, {title}, {album} and {track} from the tags' },
]

/** The templates typed into the fields. */
export const typedIn = (inputs: Map<keyof NameTemplates, HTMLInputElement>): NameTemplates => {
  const typed = (key: keyof NameTemplates): string => inputs.get(key)?.value ?? ''
  return { film: typed('film'), episode: typed('episode'), audio: typed('audio') }
}
