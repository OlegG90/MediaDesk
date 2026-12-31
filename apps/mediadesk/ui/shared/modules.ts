import { invoke } from '@tauri-apps/api/core'

/** A part of the app that can be turned off. */
export interface Module {
  id: string
  label: string
  what: string
  /** The files it is for, in words. */
  takes: string[]
  on: boolean
  /** Why it can't run on this computer. */
  problem?: string
}

export interface Modules {
  files: Module[]
  agent: Module[]
  catalogs: Module[]
}

/** The module that changes tags. */
export const EDIT_TAGS = 'edit-tags'

/** The module that changes the tags of books. */
export const EDIT_BOOK_TAGS = 'edit-book-tags'

/** The module that says what is wrong with books. */
export const CHECK_BOOKS = 'check:books'

/** The module that searches the web for the agent. */
export const WEB_SEARCH = 'web-search'

/** The ids of those that are off, as last read. */
let off = new Set<string>()
const listeners: (() => void)[] = []

/** Whether the module is on. The app itself refuses what one that is off would do. */
export const isOn = (id: string): boolean => !off.has(id)

/** Runs `listener` when the modules were read or changed. */
export const onModules = (listener: () => void): number => listeners.push(listener)

/** Counts the switches turned: what was read before the last one is out of date. */
let turned = 0

/** Reads every module. */
export async function loadModules(): Promise<Modules> {
  const before = turned
  const modules = await invoke<Modules>('modules')
  if (before === turned) {
    off = new Set([...modules.files, ...modules.agent, ...modules.catalogs].filter(({ on }) => !on).map(({ id }) => id))
    tell()
  }
  return modules
}

function tell(): void {
  for (const listener of listeners) listener()
}

/** Turns a module on or off. */
export async function setModule(id: string, on: boolean): Promise<void> {
  await invoke('set_module', { id, on })
  turned++
  if (on) off.delete(id)
  else off.add(id)
  tell()
}
