import './style.css'
import * as music from '@mediahub/ui-music'
import { attempt, NavPane, type Page, type SectionView } from '@mediahub/ui-shared'
import * as video from '@mediahub/ui-video'
import { invoke } from '@tauri-apps/api/core'
import { BooksPage, breaderStatus } from './books'

interface Settings {
  tray: boolean
  autostart: boolean
}

/** The app's own pages; the sections' pages are `<section>:<page>`. */
const APP = 'app'
const BOOKS = 'books'
/** Coming back to the window rescans the folders, but not more often than this. */
const RESCAN_AFTER = 60_000

const byId = <T extends HTMLElement = HTMLElement>(id: string): T => document.getElementById(id) as T

const appView = byId('app')
const setTrayEl = byId<HTMLInputElement>('set-tray')
const setAutostartEl = byId<HTMLInputElement>('set-autostart')
const breaderPathEl = byId<HTMLInputElement>('breader-path')
const books = new BooksPage(byId('books'))

const sections: Record<string, SectionView> = {
  video: video.mount(byId('video')),
  music: music.mount(byId('music')),
}
const groups = Object.entries(sections).map(([id, section]) => ({
  id,
  label: section.label,
  icon: section.icon,
  items: section.pages.map((page) => ({ ...page, id: `${id}:${page.id}` })),
}))
const pane = new NavPane(
  byId('layout'),
  [...groups, { id: BOOKS, label: 'Books', icon: 'books' }, { id: APP, label: 'Settings', icon: 'settings' }],
  show,
)

function show(id: string): void {
  pane.select(id)
  const [shown, page] = id.split(':')
  for (const [name, section] of Object.entries(sections)) {
    if (name === shown) section.show(page as Page)
    else section.hide()
  }
  if (id === BOOKS) books.show()
  else books.hide()
  appView.hidden = id !== APP
  if (id === APP) void loadSettings()
}

async function loadSettings(): Promise<void> {
  const settings = await invoke<Settings>('get_settings')
  setTrayEl.checked = settings.tray
  setAutostartEl.checked = settings.autostart
  await showBreader()
}

async function showBreader(): Promise<void> {
  const { found, path, configured } = await breaderStatus()
  byId('breader-status').textContent = found ? `Found: ${path}` : 'Not found'
  breaderPathEl.value = configured ?? ''
}

byId('breader-form').addEventListener('submit', (event) => {
  event.preventDefault()
  void attempt(byId('breader-error'), async () => {
    await invoke('set_breader_path', { path: breaderPathEl.value.trim() || null })
    await showBreader()
  })
})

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
  for (const section of Object.values(sections)) section.rescan()
}

show('video:library')
rescan()
window.addEventListener('focus', rescan)
