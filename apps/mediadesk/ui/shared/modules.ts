import { invoke } from '@tauri-apps/api/core'

/** A part of the app that can be turned off. */
export interface Module {
  id: string
  label: string
  what: string
  on: boolean
  /** Why it can't run on this computer. */
  problem?: string
}

export interface Modules {
  files: Module[]
  catalogs: Module[]
}

/** The module that changes tags. */
export const EDIT_TAGS = 'edit-tags'

/** The ids of those that are off, as last read. */
let off = new Set<string>()
const listeners: (() => void)[] = []

/** Whether the module is on. The app itself refuses what one that is off would do. */
export const isOn = (id: string): boolean => !off.has(id)

/** Runs `listener` when the modules were read or changed. */
export const onModules = (listener: () => void): number => listeners.push(listener)

/** Reads every module. */
export async function loadModules(): Promise<Modules> {
  const modules = await invoke<Modules>('modules')
  off = new Set(Object.values(modules).flat().flatMap(({ id, on }: Module) => (on ? [] : [id])))
  for (const listener of listeners) listener()
  return modules
}

/** Turns a module on or off. */
export async function setModule(id: string, on: boolean): Promise<void> {
  await invoke('set_module', { id, on })
  await loadModules()
}
