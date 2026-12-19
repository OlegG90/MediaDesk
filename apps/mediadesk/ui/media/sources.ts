import { invoke } from '@tauri-apps/api/core'

/** Runs a command with its button off until the end. */
async function whileOff(trigger: HTMLButtonElement, run: () => Promise<unknown>): Promise<void> {
  trigger.disabled = true
  try {
    await run()
  } finally {
    trigger.disabled = false
  }
}

/** Asks for a folder and adds it; `trigger` is off until its first scan ends. Fails with the reason. */
export const addFolder = (trigger: HTMLButtonElement): Promise<void> =>
  whileOff(trigger, async () => {
    const path = await invoke<string | null>('pick_folder')
    if (path) await invoke('add_source', { path })
  })

/** Asks for a folder and puts its path into the field. */
export async function pickInto(field: HTMLInputElement): Promise<void> {
  const path = await invoke<string | null>('pick_folder')
  if (path) field.value = path
}

/** Has Windows ask for the name and password of a network folder; `trigger` is off until it ends. Fails with the reason. */
export const signIn = (id: string, trigger: HTMLButtonElement): Promise<void> =>
  whileOff(trigger, () => invoke('sign_in', { id }))

/** Rescans the folders; `trigger` is off until the end. */
export const rescan = (trigger: HTMLButtonElement): Promise<void> =>
  whileOff(trigger, () => invoke('rescan').catch(console.error))
