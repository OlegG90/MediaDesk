import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { attempt, el } from './dom'
import { ModuleSettings } from './modules'
import { NavPane } from './pane'
import { Programs, sectionPrograms } from './programs'
import { rescanOnFocus } from './rescan'
import type { Page, SectionView } from './section'
import type { AskedFile } from './types'

/** Runs a section as an app of its own: its pages fill the window, and its settings have the window's too. */
export function runStandalone(mount: (container: HTMLElement) => SectionView): void {
  const container = el('div')
  const content = el('main', 'content', container)
  const layout = el('div', 'layout', content)
  document.body.append(layout)
  const section = mount(container)
  const modules = new ModuleSettings(section.media)
  const programs = new Programs(() => show('settings'), sectionPrograms(section.media))
  content.prepend(programs.notice)
  section.addSettings(programs.settings, ...traySetting(section), modules.element)
  void section.opened.then(() => programs.load())
  const pane = new NavPane(layout, section.pages, (id) => show(id as Page))
  const show = (page: Page): void => {
    pane.select(page)
    section.show(page)
    if (page !== 'settings') return
    void modules.load()
    void programs.load()
  }
  show('library')
  rescanOnFocus([section])

  let latest = 0
  const showAsked = async (): Promise<void> => {
    const turn = ++latest
    const file = await invoke<AskedFile | null>('asked_file', { mediaType: section.media })
    // A file asked for later was quicker to find.
    if (!file || turn !== latest) return
    show('library')
    section.showFile(file)
  }
  // Listening first: a file asked for in between is then not missed.
  section.opened
    .then(() => listen('file-asked', () => void showAsked().catch(console.error)))
    .then(showAsked)
    .catch(console.error)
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
