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
