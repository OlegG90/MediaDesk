import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import './shared/style.css'
import './agent.css'
import { ActionSettings } from './actions'
import { AgentPanel } from './agent'
import { AgentSettings } from './agent-settings'
import { MediaPage } from './media/page'
import { ModuleSettings } from './modules'
import { NameSettings } from './names'
import { Programs } from './programs'
import { attempt } from './shared/dom'
import { NavPane } from './shared/pane'
import type { AskedFile } from './shared/types'

interface Settings {
  tray: boolean
  autostart: boolean
}

type Page = 'media' | 'catalogs' | 'system'
/** Opens and closes the panel beside the pages. */
const AGENT = 'agent'

const byId = <T extends HTMLElement = HTMLElement>(id: string): T => document.getElementById(id) as T

const systemView = byId('system')
const setTrayEl = byId<HTMLInputElement>('set-tray')
const setAutostartEl = byId<HTMLInputElement>('set-autostart')

const agent = new AgentPanel(() => media.rescan())
const media = new MediaPage((what, entries) => agent.ask(what, entries))
byId('work').append(agent.element)

const names = new NameSettings()
const actions = new ActionSettings()
const programs = new Programs(
  () => show('system'),
  (id) => {
    if (id === 'pi') agent.retry()
    // What couldn't be read without it can be now.
    else media.rescan()
  },
)
const agentSettings = new AgentSettings(() => void agent.place().catch(console.error))
const modules = new ModuleSettings()
byId('content').prepend(programs.notice, media.element)
systemView.append(names.element, actions.element, programs.settings, agentSettings.element, modules.element)

const pane = new NavPane(
  byId('layout'),
  [
    { id: 'media', label: 'Media', icon: 'video' },
    { id: 'catalogs', label: 'Catalogs', icon: 'network' },
    { id: AGENT, label: 'Agent', icon: 'chat' },
    { id: 'system', label: 'System', icon: 'settings' },
  ],
  (id) => (id === AGENT ? agent.toggle() : show(id as Page)),
)

function show(page: Page): void {
  pane.select(page)
  if (page === 'media') media.show()
  else media.hide()
  byId('catalogs').hidden = page !== 'catalogs'
  systemView.hidden = page !== 'system'
  if (page === 'system') void loadSettings().catch(console.error)
}

async function loadSettings(): Promise<void> {
  const toggles = attempt(byId('system-error'), async () => {
    const settings = await invoke<Settings>('get_settings')
    setTrayEl.checked = settings.tray
    setAutostartEl.checked = settings.autostart
  })
  await Promise.all([toggles, names.load(), actions.load(), programs.load(), agentSettings.load(), modules.load()])
}

setTrayEl.addEventListener('change', () => {
  invoke('set_tray', { enabled: setTrayEl.checked }).catch(console.error)
})

setAutostartEl.addEventListener('change', () => {
  invoke('set_autostart', { enabled: setAutostartEl.checked }).catch(console.error)
})

let latest = 0
/** Shows the file the app was started with, if there is one. */
async function showAsked(): Promise<void> {
  const turn = ++latest
  const file = await invoke<AskedFile | null>('asked_file')
  // A file asked for later was quicker to find.
  if (!file || turn !== latest) return
  show('media')
  media.showFile(file)
}

show('media')
void programs.load()
// Listening first: a file asked for in between is then not missed.
listen('file-asked', () => void showAsked().catch(console.error))
  .then(showAsked)
  .catch(console.error)
