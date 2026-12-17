import { invoke } from '@tauri-apps/api/core'
import { attempt, el } from './dom'
import { NavPane } from './pane'
import { rescanOnFocus } from './rescan'
import type { Page, SectionView } from './section'

/** Runs a section as an app of its own: its pages fill the window, and its settings have the window's too. */
export function runStandalone(mount: (container: HTMLElement) => SectionView): void {
  const container = el('div')
  const layout = el('div', 'layout', el('main', 'content', container))
  document.body.append(layout)
  const section = mount(container)
  section.addSettings(...traySetting(section))
  const pane = new NavPane(layout, section.pages, (id) => show(id as Page))
  const show = (page: Page): void => {
    pane.select(page)
    section.show(page)
  }
  show('library')
  rescanOnFocus([section])
}

function traySetting({ media, opened }: SectionView): HTMLElement[] {
  const tray = el('input')
  tray.type = 'checkbox'
  const error = el('p', 'error')
  error.hidden = true
  tray.addEventListener('change', () => {
    void attempt(error, () => invoke('set_tray', { mediaType: media, enabled: tray.checked }))
  })
  void attempt(error, async () => {
    await opened
    tray.checked = await invoke<boolean>('get_tray', { mediaType: media })
  })
  const label = el('label', 'card setting', el('span', 'card-text', 'Hide to tray on close'), tray)
  return [el('h2', '', 'Window'), error, label]
}
