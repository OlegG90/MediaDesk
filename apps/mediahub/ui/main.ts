import './agent.css'
import * as music from '@mediahub/ui-music'
import { attempt, ModuleSettings, type NavItem, NavPane, rescanOnFocus, type Page, type SectionView } from '@mediahub/ui-shared'
import * as video from '@mediahub/ui-video'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { AgentPanel } from './agent'
import { AgentSettings } from './agent-settings'
import { BooksSection } from './books'

interface Settings {
  tray: boolean
  autostart: boolean
}

interface BreaderStatus {
  path?: string
  configured?: string
}

/** The app's own pages; the sections' pages are `<section>:<page>`. */
const APP = 'app'
const BOOKS = 'books'
/** Opens and closes the panel beside the pages. */
const AGENT = 'agent'

const byId = <T extends HTMLElement = HTMLElement>(id: string): T => document.getElementById(id) as T

const appView = byId('app')
const setTrayEl = byId<HTMLInputElement>('set-tray')
const setAutostartEl = byId<HTMLInputElement>('set-autostart')
const breaderPathEl = byId<HTMLInputElement>('breader-path')
const inBooks = (page: NavItem): NavItem => ({ ...page, id: `${BOOKS}:${page.id}` })
const books = new BooksSection(byId(BOOKS), (pages, shown) => {
  pane.setItems(BOOKS, pages.map(inBooks))
  if (!books.hidden) pane.select(`${BOOKS}:${shown}`)
})

const agent = new AgentPanel(() => sections.video.rescan())
byId('work').append(agent.element)
const agentSettings = new AgentSettings(() => void agent.place().catch(console.error))
const modules = new ModuleSettings('video', 'music')
appView.append(agentSettings.element, modules.element)

const sections: Record<string, SectionView> = {
  video: video.mount(byId('video'), (what, entries) => agent.ask(what, entries)),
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
  [
    ...groups,
    { id: BOOKS, label: 'Books', icon: 'books', items: BooksSection.pages.map(inBooks) },
    { id: AGENT, label: 'Agent', icon: 'chat' },
    { id: APP, label: 'System', icon: 'settings' },
  ],
  show,
)

function show(id: string): void {
  if (id === AGENT) return agent.toggle()
  pane.select(id)
  const [shown, page] = id.split(':')
  for (const [name, section] of Object.entries(sections)) {
    if (name === shown) section.show(page as Page)
    else section.hide()
  }
  if (shown === BOOKS) books.show(page)
  else books.hide()
  appView.hidden = id !== APP
  if (id === APP) void loadSettings()
}

async function loadSettings(): Promise<void> {
  const settings = await invoke<Settings>('get_settings')
  setTrayEl.checked = settings.tray
  setAutostartEl.checked = settings.autostart
  await Promise.all([showBreader(), agentSettings.load(), modules.load()])
}

async function showBreader(): Promise<void> {
  const { path, configured } = await invoke<BreaderStatus>('breader_status')
  byId('breader-status').textContent = path
    ? `Books uses the library of ${path}`
    : 'Not found: Books uses the library kept for your Windows account.'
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

// A book's window asks for the library.
listen<string>('show-page', ({ payload }) => show(payload)).catch(console.error)
show(location.hash.slice(1) || 'video:library')
rescanOnFocus(Object.values(sections))
