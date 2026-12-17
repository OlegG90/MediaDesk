import { invoke } from '@tauri-apps/api/core'
import type { MediaType } from './types'

/** Asks for a folder and adds it; `trigger` is off until its first scan ends. Fails with the reason. */
export async function addFolder(media: MediaType, trigger: HTMLButtonElement): Promise<void> {
  trigger.disabled = true
  try {
    const path = await invoke<string | null>('pick_folder')
    if (path) await invoke('add_source', { mediaType: media, path })
  } finally {
    trigger.disabled = false
  }
}

/** Rescans the section's folders; `trigger` is off until the end. */
export async function rescan(media: MediaType, trigger: HTMLButtonElement): Promise<void> {
  trigger.disabled = true
  try {
    await invoke('rescan', { mediaType: media })
  } catch (error) {
    console.error(error)
  } finally {
    trigger.disabled = false
  }
}
