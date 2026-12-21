import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import './shared/style.css'
import './agent.css'
import { ActionSettings } from './actions'
import { AgentPanel } from './agent'
import { AgentSettings } from './agent-settings'
import { CatalogsPage } from './catalogs'
import { GeneralSettings } from './general'
import { isOffline, kindOf } from './media/library'
import { MediaPage } from './media/page'
import { ModuleSettings } from './modules'
import { NameSettings } from './names'
import { Programs } from './programs'
import { RunStrip } from './runs'
import { el, find } from './shared/dom'
import { Layout } from './shared/layout'
import { loadModules } from './shared/modules'
import { NavPane, type NavGroup, type NavItem } from './shared/pane'
import type { AskedFile, Source } from './shared/types'

/** One panel of the settings, a page of its own. */
interface Panel extends NavItem {
  page: HTMLElement
  load: () => Promise<void>
  leave?: () => void
}

/** The views of the right panel. */
const DETAILS = 'details'
const AGENT = 'agent'

const byId = (id: string): HTMLElement => find(document, `#${id}`)

const runs = new RunStrip()
const watchRuns = (): void => void runs.watch().catch(console.error)
byId('layout').after(runs.element)
const agent = new AgentPanel({ reveal: () => layout.show(AGENT), onRenamed: () => media.rescan() })
const catalogs = new CatalogsPage()
/** Each added folder is an item under Media. */
const mediaGroup: NavGroup = { id: 'media', label: 'Media', icon: 'video', items: [], isPage: true }
const folderItem = (source: Source): string => `media:${source.id}`
const media = new MediaPage({
  ask: (what, entries) => agent.ask(what, entries),
  put: (what, entries) => agent.ask(what, entries, true),
  revealDetails: () => layout.show(DETAILS),
  onToolStarted: watchRuns,
  onPlace: (source) => {
    if (!media.element.hidden) pane.select(source ? folderItem(source) : 'media')
  },
  onFolders: (sources, names) => {
    mediaGroup.items = sources.map((source) => ({
      id: folderItem(source),
      label: names.get(source.id) ?? source.path,
      icon: kindOf(source).icon,
      title: isOffline(source) ? `${source.path} (offline)` : source.path,
      away: isOffline(source),
    }))
    pane.render()
  },
})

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
const agentSettings = new AgentSettings()
const modules = new ModuleSettings()
byId('content').prepend(programs.notice, media.element)

/** A page for the element, under the panel's name. */
const titled = (item: NavItem, element: HTMLElement, load: () => Promise<void>): Panel => ({
  ...item,
  page: el('section', 'page', el('h1', '', item.label), element),
  load,
})
const panels: Panel[] = []
const addPanel = (panel: Panel): void => {
  panel.page.hidden = true
  panels.push(panel)
  byId('content').append(panel.page)
}
addPanel(titled({ id: 'general', label: 'General', icon: 'monitor' }, general.element, () => general.load()))
addPanel(titled({ id: 'names', label: 'File names', icon: 'pencil' }, names.element, () => names.load()))
addPanel({
  id: 'catalogs',
  label: 'Catalogs',
  icon: 'network',
  page: catalogs.element,
  load: () => catalogs.load(),
  leave: () => catalogs.leave(),
})
addPanel(titled({ id: 'actions', label: 'Actions', icon: 'bolt' }, actions.element, () => actions.load()))
addPanel(titled({ id: 'programs', label: 'Programs', icon: 'grid' }, programs.settings, () => programs.load()))
addPanel(titled({ id: 'agent-settings', label: 'Agent', icon: 'chat' }, agentSettings.element, () => agentSettings.load()))
addPanel(titled({ id: 'modules', label: 'Modules', icon: 'plug' }, modules.element, () => modules.load()))

const pane = new NavPane(
  [mediaGroup, { id: 'system', label: 'System', icon: 'settings', items: panels }],
  (id) => show(id),
)
const layout = new Layout(byId('layout'), pane.element, [
  { id: DETAILS, label: 'Details', icon: 'info', element: media.details.element },
  { id: AGENT, label: 'Agent', icon: 'chat', element: agent.element, onShow: () => agent.shown() },
])

function show(page: string): void {
  pane.select(page)
  const [place, sourceId] = page.split(':')
  if (place === 'media') media.show(sourceId)
  else media.hide()
  for (const panel of panels) {
    if (panel.id !== page && !panel.page.hidden) panel.leave?.()
    panel.page.hidden = panel.id !== page
  }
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
void loadModules().catch(console.error)
// The page may have been loaded again while a tool runs.
watchRuns()
// Listening first: a file asked for in between is then not missed.
listen('file-asked', () => void showAsked().catch(console.error))
  .then(showAsked)
  .catch(console.error)
