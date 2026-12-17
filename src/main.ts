import './style.css'
import * as music from '@mediahub/ui-music'
import { NavPane, type Page, type SectionView } from '@mediahub/ui-shared'
import * as video from '@mediahub/ui-video'
import { invoke } from '@tauri-apps/api/core'
import * as books from './books'

interface Settings {
  tray: boolean
  autostart: boolean
}

/** The app's own page; the sections' pages are `<section>:<page>`. */
const APP = 'app'
/** Coming back to the window rescans the folders, but not more often than this. */
const RESCAN_AFTER = 60_000

const byId = <T extends HTMLElement = HTMLElement>(id: string): T => document.getElementById(id) as T

const appView = byId('app')
const setTrayEl = byId<HTMLInputElement>('set-tray')
const setAutostartEl = byId<HTMLInputElement>('set-autostart')

const sections: Record<string, SectionView> = {
  video: video.mount(byId('video')),
  music: music.mount(byId('music')),
  books: books.mount(byId('books')),
}
const groups = Object.entries(sections).map(([id, section]) => ({
  id,
  label: section.label,
  icon: section.icon,
  items: section.pages.map((page) => ({ ...page, id: `${id}:${page.id}` })),
}))
const pane = new NavPane(byId('layout'), [...groups, { id: APP, label: 'Settings', icon: 'settings' }], show)

function show(id: string): void {
  pane.select(id)
  const [shown, page] = id.split(':')
  for (const [name, section] of Object.entries(sections)) {
    if (name === shown) section.show(page as Page)
    else section.hide()
  }
  appView.hidden = id !== APP
  if (id === APP) void loadSettings()
}

async function loadSettings(): Promise<void> {
  const settings = await invoke<Settings>('get_settings')
  setTrayEl.checked = settings.tray
  setAutostartEl.checked = settings.autostart
}

setTrayEl.addEventListener('change', () => {
  invoke('set_tray', { enabled: setTrayEl.checked }).catch(console.error)
})

setAutostartEl.addEventListener('change', () => {
  invoke('set_autostart', { enabled: setAutostartEl.checked }).catch(console.error)
})

let scanned = -Infinity
function rescan(): void {
  if (performance.now() - scanned < RESCAN_AFTER) return
  scanned = performance.now()
  invoke('rescan').catch(console.error)
}

show('video:library')
rescan()
window.addEventListener('focus', rescan)
