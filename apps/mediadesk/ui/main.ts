import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import './shared/style.css'
import './agent.css'
import { ActionSettings } from './actions'
import { AgentPanel } from './agent'
import { AgentSettings } from './agent-settings'
import { Catalogs } from './catalogs'
import { GeneralSettings } from './general'
import { isOffline, kindOf, sourceNames } from './media/library'
import { MediaPage } from './media/page'
import { ModuleSettings } from './modules'
import { NameSettings } from './names'
import { Programs } from './programs'
import { el, find } from './shared/dom'
import { NavPane, type NavGroup, type NavItem } from './shared/pane'
import type { AskedFile, Source } from './shared/types'

/** One panel of the settings, a page of its own. */
interface Panel extends NavItem {
  element: HTMLElement
  load: () => Promise<void>
}

/** Opens and closes the panel beside the pages. */
const AGENT = 'agent'

const byId = (id: string): HTMLElement => find(document, `#${id}`)

const agent = new AgentPanel(() => media.rescan())
const catalogs = new Catalogs()
/** Each folder in Media is an item under it. */
const mediaGroup: NavGroup = { id: 'media', label: 'Media', icon: 'video', items: [], isPage: true }
const folderItem = (source: Source): string => `media:${source.id}`
const media = new MediaPage({
  ask: (what, entries) => agent.ask(what, entries),
  onPlace: (source) => {
    if (!media.element.hidden) pane.select(source ? folderItem(source) : 'media')
  },
  onFolders: (sources) => {
    const names = sourceNames(sources)
    catalogs.update(sources)
    mediaGroup.items = sources.filter(({ hidden }) => !hidden).map((source) => ({
      id: folderItem(source),
      label: names.get(source.id) ?? source.path,
      icon: kindOf(source).icon,
      title: isOffline(source) ? `${source.path} (offline)` : source.path,
      away: isOffline(source),
    }))
    pane.render()
  },
})
byId('work').append(agent.element)

const general = new GeneralSettings()
const names = new NameSettings()
const actions = new ActionSettings()
const programs = new Programs(
  () => show('programs'),
  (id) => {
    if (id === 'pi') agent.retry()
    // What couldn't be read without it can be now.
    else media.rescan()
  },
)
const agentSettings = new AgentSettings(() => void agent.place().catch(console.error))
const modules = new ModuleSettings()
byId('content').prepend(programs.notice, media.element, catalogs.element)

const panels: Panel[] = [
  { id: 'general', label: 'General', icon: 'monitor', element: general.element, load: () => general.load() },
  { id: 'names', label: 'File names', icon: 'pencil', element: names.element, load: () => names.load() },
  { id: 'actions', label: 'Actions', icon: 'bolt', element: actions.element, load: () => actions.load() },
  { id: 'programs', label: 'Programs', icon: 'grid', element: programs.settings, load: () => programs.load() },
  { id: 'agent-settings', label: 'Agent', icon: 'chat', element: agentSettings.element, load: () => agentSettings.load() },
]
const pages = new Map<string, HTMLElement>()
panels.forEach(addPage)

/** Puts the panel beside the other pages, under its name. */
function addPage({ id, label, element }: Panel): void {
  const page = el('section', 'page', el('h1', '', label), element)
  page.hidden = true
  pages.set(id, page)
  byId('content').append(page)
}

const pane = new NavPane(
  byId('layout'),
  [
    mediaGroup,
    { id: 'catalogs', label: 'Catalogs', icon: 'network' },
    { id: AGENT, label: 'Agent', icon: 'chat' },
    { id: 'system', label: 'System', icon: 'settings', items: panels },
  ],
  (id) => (id === AGENT ? agent.toggle() : show(id)),
)

function show(page: string): void {
  pane.select(page)
  const [place, sourceId] = page.split(':')
  if (place === 'media') media.show(sourceId)
  else media.hide()
  if (page === 'catalogs') catalogs.show()
  else catalogs.hide()
  for (const [id, element] of pages) element.hidden = id !== page
  void panels.find(({ id }) => id === page)?.load().catch(console.error)
}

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
// No panel for the modules while there are none.
modules.load().then(() => {
  if (modules.element.hidden) return
  const panel: Panel = { id: 'modules', label: 'Modules', icon: 'plug', element: modules.element, load: () => modules.load() }
  panels.push(panel)
  addPage(panel)
  pane.render()
}, console.error)
// Listening first: a file asked for in between is then not missed.
listen('file-asked', () => void showAsked().catch(console.error))
  .then(showAsked)
  .catch(console.error)
