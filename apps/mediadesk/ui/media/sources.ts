import { invoke } from '@tauri-apps/api/core'

/** Asks for a folder and adds it; `trigger` is off until its first scan ends. Fails with the reason. */
export async function addFolder(trigger: HTMLButtonElement): Promise<void> {
  trigger.disabled = true
  try {
    const path = await invoke<string | null>('pick_folder')
    if (path) await invoke('add_source', { path })
  } finally {
    trigger.disabled = false
  }
}

/** Asks for a folder and puts its path into the field. */
export async function pickInto(field: HTMLInputElement): Promise<void> {
  const path = await invoke<string | null>('pick_folder')
  if (path) field.value = path
}

/** Has Windows ask for the name and password of a network folder; `trigger` is off until it ends. Fails with the reason. */
export async function signIn(id: string, trigger: HTMLButtonElement): Promise<void> {
  trigger.disabled = true
  try {
    await invoke('sign_in', { id })
  } finally {
    trigger.disabled = false
  }
}

/** Rescans the folders; `trigger` is off until the end. */
export async function rescan(trigger: HTMLButtonElement): Promise<void> {
  trigger.disabled = true
  try {
    await invoke('rescan')
  } catch (error) {
    console.error(error)
  } finally {
    trigger.disabled = false
  }
}
