import { invoke } from '@tauri-apps/api/core'
import { formatDuration, formatSize } from './format'

type MediaType = 'video' | 'music' | 'books'
type Section = 'library' | 'catalogs' | 'settings'
type NavId = `${MediaType}:${Section}` | 'system'
type ViewMode = 'flat' | 'tree'
type SortBy = 'name' | 'date'

interface Status {
  state: 'unknown' | 'available' | 'unavailable'
  reason?: string
}

interface Source {
  id: string
  mediaType: MediaType
  path: string
  status: Status
}

interface Entry {
  key: string
  folder: string
  name: string
  size: number
  mtime: number
  mediaType: MediaType
  sourceId: string
}

interface Settings {
  tray: boolean
  autostart: boolean
}

interface StreamInfo {
  codecType: string
  codecName?: string
  width?: number
  height?: number
  channels?: number
  sampleRate?: number
  language?: string
}

interface VideoInfo {
  container?: string
  durationSecs?: number
  sizeBytes?: number
  bitRate?: number
  streams: StreamInfo[]
}

interface MusicInfo {
  title?: string
  artist?: string
  album?: string
  track?: number
  lyrics?: string
  codec?: string
  durationSecs?: number
  sampleRate?: number
  channels?: number
  bitRate?: number
}

interface TagEdit {
  title?: string
  artist?: string
  album?: string
  track?: number
  lyrics?: string
}

interface RenameItem {
  oldName: string
  newName: string
}

interface BreaderStatus {
  found: boolean
  path?: string
  configured?: string
}

interface Action {
  id: string
  name: string
  mediaType: MediaType
  command: string
  args: string
}

interface TreeNode {
  name: string
  files: Entry[]
  children: TreeNode[]
}

const SECTIONS: { media: MediaType; label: string }[] = [
  { media: 'video', label: 'Video' },
  { media: 'music', label: 'Music' },
  { media: 'books', label: 'Books' },
]

function splitNav(nav: NavId): { media: MediaType; section: Section } | null {
  if (nav === 'system') return null
  const [media, section] = nav.split(':') as [MediaType, Section]
  return { media, section }
}

function mediaLabel(media: MediaType): string {
  return SECTIONS.find((section) => section.media === media)!.label
}

let nav: NavId = 'video:library'
let viewMode: ViewMode = 'flat'
let sortBy: SortBy = 'name'
let sortAsc = true
let searchQuery = ''
let openEntry: Entry | null = null
let musicEntry: Entry | null = null
let currentEntries: Entry[] = []
let currentSources: Source[] = []

const libraryView = document.getElementById('library-view')!
const catalogsView = document.getElementById('catalogs-view')!
const sourcesView = document.getElementById('sources-view')!
const settingsView = document.getElementById('settings-view')!
const contentHead = document.getElementById('content-head')!
const entriesEl = document.getElementById('entries')!
const catalogsTitle = document.getElementById('catalogs-title')!
const sourcesEl = document.getElementById('sources')!
const sourcesTitle = document.getElementById('sources-title')!
const addFolderEl = document.getElementById('add-folder') as HTMLButtonElement
const rescanEl = document.getElementById('rescan') as HTMLButtonElement
const actionsEl = document.getElementById('actions')!
const addActionForm = document.getElementById('add-action') as HTMLFormElement
const actionName = document.getElementById('action-name') as HTMLInputElement
const actionCommand = document.getElementById('action-command') as HTMLInputElement
const actionArgs = document.getElementById('action-args') as HTMLInputElement
const setTrayEl = document.getElementById('set-tray') as HTMLInputElement
const setAutostartEl = document.getElementById('set-autostart') as HTMLInputElement
const videoDetail = document.getElementById('video-detail')!
const videoDetailTitle = document.getElementById('video-detail-title')!
const videoDetailRows = document.getElementById('video-detail-rows')!
const videoDetailStreams = document.getElementById('video-detail-streams')!
const videoOpen = document.getElementById('video-open') as HTMLButtonElement
const videoClose = document.getElementById('video-close') as HTMLButtonElement
const musicDetail = document.getElementById('music-detail')!
const musicDetailTitle = document.getElementById('music-detail-title')!
const musicDetailRows = document.getElementById('music-detail-rows')!
const musicDetailLyrics = document.getElementById('music-detail-lyrics')!
const tagEdit = document.getElementById('tag-edit')!
const tagEditTitle = document.getElementById('tag-edit-title')!
const musicEdit = document.getElementById('music-edit') as HTMLFormElement
const meTitle = document.getElementById('me-title') as HTMLInputElement
const meArtist = document.getElementById('me-artist') as HTMLInputElement
const meAlbum = document.getElementById('me-album') as HTMLInputElement
const meTrack = document.getElementById('me-track') as HTMLInputElement
const meLyrics = document.getElementById('me-lyrics') as HTMLTextAreaElement
const tagEditCancel = document.getElementById('tag-edit-cancel') as HTMLButtonElement
const musicClose = document.getElementById('music-close') as HTMLButtonElement
const renameView = document.getElementById('rename-view')!
const renameForm = document.getElementById('rename-form') as HTMLFormElement
const renameTemplate = document.getElementById('rename-template') as HTMLInputElement
const renamePreviewBtn = document.getElementById('rename-preview') as HTMLButtonElement
const renameList = document.getElementById('rename-list')!
const renameApplyBtn = document.getElementById('rename-apply') as HTMLButtonElement
const booksHint = document.getElementById('books-hint')!
const breaderView = document.getElementById('breader-view')!
const breaderStatus = document.getElementById('breader-status')!
const breaderForm = document.getElementById('breader-form') as HTMLFormElement
const breaderPath = document.getElementById('breader-path') as HTMLInputElement
const contextMenu = document.getElementById('context-menu')!
const ctxOpen = document.getElementById('ctx-open') as HTMLButtonElement
const ctxDetails = document.getElementById('ctx-details') as HTMLButtonElement
const ctxEditTags = document.getElementById('ctx-edit-tags') as HTMLButtonElement
const ctxActions = document.getElementById('ctx-actions')!
const modeButtons = document.querySelectorAll<HTMLButtonElement>('#mode-seg button')
const sortButtons = document.querySelectorAll<HTMLButtonElement>('#sort-seg button')
const sortDirEl = document.getElementById('sort-dir') as HTMLButtonElement
const searchEl = document.getElementById('search') as HTMLInputElement

for (const head of document.querySelectorAll<HTMLButtonElement>('.section-head')) {
  const list = document.getElementById(head.getAttribute('aria-controls')!)!
  head.addEventListener('click', () => {
    const open = head.getAttribute('aria-expanded') === 'true'
    head.setAttribute('aria-expanded', String(!open))
    list.hidden = open
  })
}

for (const item of document.querySelectorAll<HTMLButtonElement>('.side-item')) {
  item.addEventListener('click', () => show(item.dataset.nav as NavId))
}

for (const button of modeButtons) {
  button.addEventListener('click', () => {
    viewMode = button.dataset.mode as ViewMode
    setSegActive(modeButtons, 'mode', viewMode)
    rerender()
  })
}

for (const button of sortButtons) {
  button.addEventListener('click', () => {
    sortBy = button.dataset.sort as SortBy
    setSegActive(sortButtons, 'sort', sortBy)
    rerender()
  })
}

sortDirEl.addEventListener('click', () => {
  sortAsc = !sortAsc
  sortDirEl.textContent = sortAsc ? '↑' : '↓'
  rerender()
})

searchEl.addEventListener('input', () => {
  searchQuery = searchEl.value.trim().toLowerCase()
  rerender()
})

function setSegActive(buttons: NodeListOf<HTMLButtonElement>, key: 'mode' | 'sort', value: string): void {
  for (const button of buttons) {
    button.classList.toggle('active', button.dataset[key] === value)
  }
}

function renderNav(): void {
  for (const item of document.querySelectorAll<HTMLButtonElement>('.side-item')) {
    item.classList.toggle('active', item.dataset.nav === nav)
  }
}

function show(next: NavId): void {
  nav = next
  const split = splitNav(next)
  libraryView.hidden = !(split?.section === 'library')
  catalogsView.hidden = !(split?.section === 'catalogs')
  sourcesView.hidden = !(split?.section === 'settings')
  settingsView.hidden = next !== 'system'
  hideVideoDetail()
  hideMusicDetail()
  tagEdit.hidden = true
  hideContextMenu()
  renderNav()
  if (!split) void loadSettings()
  else if (split.section === 'library') void refreshLibrary()
  else if (split.section === 'catalogs') void refreshCatalogs()
  else void refreshSectionSettings()
}

async function refreshLibrary(): Promise<void> {
  const { media } = splitNav(nav)!
  const [sources, entries] = await Promise.all([
    invoke<Source[]>('sources'),
    invoke<Entry[]>('entries', { mediaType: media }),
  ])
  const mine = sources.filter((source) => source.mediaType === media)
  contentHead.textContent = `${mediaLabel(media)} · ${mine.length} folder(s) · ${entries.length} file(s)`
  booksHint.hidden = true
  if (media === 'books') {
    const status = await invoke<BreaderStatus>('breader_status')
    booksHint.hidden = status.found
  }
  renderEntries(entries, mine)
}

async function refreshCatalogs(): Promise<void> {
  catalogsTitle.textContent = `${mediaLabel(splitNav(nav)!.media)} catalogs`
}

async function refreshSectionSettings(): Promise<void> {
  const media = splitNav(nav)!.media
  renameView.hidden = media !== 'music'
  breaderView.hidden = media !== 'books'
  if (media === 'books') void loadBreader()
  await refreshSources()
  await refreshActions()
}

async function refreshSources(): Promise<void> {
  const { media } = splitNav(nav)!
  const sources = await invoke<Source[]>('sources')
  const mine = sources.filter((source) => source.mediaType === media)
  sourcesTitle.textContent = `${mediaLabel(media)} folders`
  renderSources(mine)
}

async function refreshActions(): Promise<void> {
  const { media } = splitNav(nav)!
  const actions = await invoke<Action[]>('actions', { mediaType: media })
  renderActions(actions)
}

async function loadSettings(): Promise<void> {
  const settings = await invoke<Settings>('get_settings')
  setTrayEl.checked = settings.tray
  setAutostartEl.checked = settings.autostart
}

function renderSources(sources: Source[]): void {
  sourcesEl.textContent = ''
  for (const source of sources) {
    const li = document.createElement('li')
    li.className = source.status.state === 'unavailable' ? 'source unavailable' : 'source'
    const span = document.createElement('span')
    let text = source.path
    if (source.status.state === 'unavailable') {
      text += source.status.reason ? ` — unavailable (${source.status.reason})` : ' — unavailable'
    }
    span.textContent = text
    const remove = document.createElement('button')
    remove.type = 'button'
    remove.textContent = 'Remove'
    remove.addEventListener('click', () => void removeSource(source.id))
    li.append(span, remove)
    sourcesEl.appendChild(li)
  }
}

function renderActions(actions: Action[]): void {
  actionsEl.textContent = ''
  for (const action of actions) {
    const li = document.createElement('li')
    const span = document.createElement('span')
    span.textContent = `${action.name} · ${action.command}`
    const remove = document.createElement('button')
    remove.type = 'button'
    remove.textContent = 'Remove'
    remove.addEventListener('click', () => void removeAction(action.id))
    li.append(span, remove)
    actionsEl.appendChild(li)
  }
}

function renderEntries(entries: Entry[], sources: Source[]): void {
  currentEntries = entries
  currentSources = sources
  entriesEl.textContent = ''
  const filtered = searchQuery ? entries.filter((e) => e.name.toLowerCase().includes(searchQuery)) : entries
  if (viewMode === 'tree') {
    for (const root of buildTree(filtered, sources)) {
      entriesEl.appendChild(renderFolder(root))
    }
  } else {
    for (const entry of sortEntries(filtered)) {
      entriesEl.appendChild(renderFile(entry))
    }
  }
}

function rerender(): void {
  renderEntries(currentEntries, currentSources)
}

function sortEntries(entries: Entry[]): Entry[] {
  const sorted = [...entries].sort((a, b) => {
    const cmp = sortBy === 'name' ? a.name.localeCompare(b.name) : a.mtime - b.mtime
    return sortAsc ? cmp : -cmp
  })
  return sorted
}

function buildTree(entries: Entry[], sources: Source[]): TreeNode[] {
  const roots: TreeNode[] = sources.map((source) => ({ name: source.path, files: [], children: [] }))
  const rootBySource = new Map(sources.map((source, index) => [source.id, roots[index]]))
  for (const entry of entries) {
    const root = rootBySource.get(entry.sourceId)
    if (!root) continue
    const dirs = entry.folder.split('/').filter((part) => part.length > 0)
    insert(root, dirs, entry)
  }
  return roots
}

function insert(node: TreeNode, dirs: string[], entry: Entry): void {
  if (dirs.length === 0) {
    node.files.push(entry)
    return
  }
  const [head, ...rest] = dirs
  let child = node.children.find((c) => c.name === head)
  if (!child) {
    child = { name: head, files: [], children: [] }
    node.children.push(child)
  }
  insert(child, rest, entry)
}

function renderFolder(folder: TreeNode): HTMLElement {
  const li = document.createElement('li')
  li.className = 'tree-folder'

  const head = document.createElement('button')
  head.type = 'button'
  head.className = 'tree-folder-head'
  const chevron = document.createElement('span')
  chevron.className = 'tree-chevron'
  chevron.textContent = '▾'
  head.append(chevron, document.createTextNode(folder.name))

  const list = document.createElement('ul')
  head.addEventListener('click', () => {
    const collapsed = list.hidden
    list.hidden = !collapsed
    chevron.textContent = collapsed ? '▾' : '▸'
  })

  li.append(head, list)
  const children = [...folder.children].sort((a, b) => a.name.localeCompare(b.name))
  for (const child of children) list.appendChild(renderFolder(child))
  for (const entry of sortEntries(folder.files)) list.appendChild(renderFile(entry))
  return li
}

function renderFile(entry: Entry): HTMLElement {
  const li = document.createElement('li')
  li.dataset.key = entry.key
  const rel = entry.folder ? `${entry.folder}/${entry.name}` : entry.name
  const media = splitNav(nav)!.media
  if (media === 'video' || media === 'music' || media === 'books') {
    const button = document.createElement('button')
    button.type = 'button'
    button.className = 'entry'
    button.textContent = entry.name
    button.title = rel
    button.addEventListener('click', () => {
      if (media === 'video') void showVideoDetail(entry)
      else if (media === 'music') void showMusicDetail(entry)
      else void openBook(entry)
    })
    li.appendChild(button)
  } else {
    li.textContent = entry.name
    li.title = rel
  }
  return li
}

function showContextMenu(entry: Entry, x: number, y: number): void {
  openEntry = entry
  contextMenu.style.left = `${x}px`
  contextMenu.style.top = `${y}px`
  const media = splitNav(nav)!.media
  ctxDetails.hidden = media === 'books'
  ctxEditTags.hidden = media !== 'music'
  contextMenu.hidden = false
  void loadContextActions(entry)
}

function hideContextMenu(): void {
  contextMenu.hidden = true
}

async function loadContextActions(entry: Entry): Promise<void> {
  const { media } = splitNav(nav)!
  const actions = await invoke<Action[]>('actions', { mediaType: media })
  ctxActions.textContent = ''
  for (const action of actions) {
    const button = document.createElement('button')
    button.type = 'button'
    button.textContent = action.name
    button.addEventListener('click', () => {
      invoke('run_action', { id: action.id, key: entry.key }).catch(console.error)
      hideContextMenu()
    })
    ctxActions.appendChild(button)
  }
}

async function showVideoDetail(entry: Entry): Promise<void> {
  openEntry = entry
  videoDetailTitle.textContent = entry.name
  videoDetailRows.textContent = ''
  videoDetailStreams.textContent = ''
  try {
    const info = await invoke<VideoInfo>('plugin:video|video_info', { key: entry.key })
    const rows: [string, string][] = []
    if (info.container) rows.push(['Container', info.container])
    if (info.durationSecs != null) rows.push(['Duration', formatDuration(info.durationSecs)])
    if (info.sizeBytes != null) rows.push(['Size', formatSize(info.sizeBytes)])
    if (info.bitRate != null) rows.push(['Bitrate', `${Math.round(info.bitRate / 1000)} kbps`])
    renderRows(videoDetailRows, rows)
    for (const stream of info.streams) {
      const li = document.createElement('li')
      li.textContent = streamText(stream)
      videoDetailStreams.appendChild(li)
    }
  } catch (error) {
    const dd = document.createElement('dd')
    dd.textContent = String(error)
    videoDetailRows.append(dd)
  }
  videoDetail.hidden = false
}

function streamText(stream: StreamInfo): string {
  const parts = [stream.codecType]
  if (stream.codecName) parts.push(stream.codecName)
  if (stream.codecType === 'video' && stream.width && stream.height) parts.push(`${stream.width}×${stream.height}`)
  if (stream.codecType === 'audio') {
    if (stream.channels) parts.push(`${stream.channels} ch`)
    if (stream.sampleRate) parts.push(`${Math.round(stream.sampleRate / 1000)} kHz`)
  }
  if (stream.language) parts.push(stream.language)
  return parts.join(' · ')
}

function renderRows(el: HTMLElement, rows: [string, string][]): void {
  for (const [label, value] of rows) {
    const dt = document.createElement('dt')
    dt.textContent = label
    const dd = document.createElement('dd')
    dd.textContent = value
    el.append(dt, dd)
  }
}

function hideVideoDetail(): void {
  videoDetail.hidden = true
}

async function showMusicDetail(entry: Entry): Promise<void> {
  musicEntry = entry
  musicDetailTitle.textContent = entry.name
  musicDetailRows.textContent = ''
  musicDetailLyrics.textContent = ''
  try {
    const info = await invoke<MusicInfo>('plugin:music|music_info', { key: entry.key })
    const rows: [string, string][] = []
    if (info.title) rows.push(['Title', info.title])
    if (info.artist) rows.push(['Artist', info.artist])
    if (info.album) rows.push(['Album', info.album])
    if (info.track != null) rows.push(['Track', String(info.track)])
    if (info.codec) rows.push(['Codec', info.codec])
    if (info.durationSecs != null) rows.push(['Duration', formatDuration(info.durationSecs)])
    if (info.sampleRate != null) rows.push(['Sample rate', `${info.sampleRate} Hz`])
    if (info.channels != null) rows.push(['Channels', String(info.channels)])
    if (info.bitRate != null) rows.push(['Bitrate', `${Math.round(info.bitRate / 1000)} kbps`])
    renderRows(musicDetailRows, rows)
    if (info.lyrics) musicDetailLyrics.textContent = info.lyrics
  } catch (error) {
    const dd = document.createElement('dd')
    dd.textContent = String(error)
    musicDetailRows.append(dd)
  }
  musicDetail.hidden = false
}

async function openTagEdit(entry: Entry): Promise<void> {
  hideContextMenu()
  musicEntry = entry
  tagEditTitle.textContent = entry.name
  try {
    const info = await invoke<MusicInfo>('plugin:music|music_info', { key: entry.key })
    meTitle.value = info.title ?? ''
    meArtist.value = info.artist ?? ''
    meAlbum.value = info.album ?? ''
    meTrack.value = info.track != null ? String(info.track) : ''
    meLyrics.value = info.lyrics ?? ''
  } catch (error) {
    console.error(error)
  }
  tagEdit.hidden = false
}

async function saveTags(): Promise<void> {
  if (!musicEntry) return
  const edit: TagEdit = {}
  if (meTitle.value.trim()) edit.title = meTitle.value.trim()
  if (meArtist.value.trim()) edit.artist = meArtist.value.trim()
  if (meAlbum.value.trim()) edit.album = meAlbum.value.trim()
  const track = Number(meTrack.value)
  if (meTrack.value !== '' && Number.isInteger(track) && track >= 0) edit.track = track
  if (meLyrics.value.trim()) edit.lyrics = meLyrics.value.trim()
  try {
    await invoke('plugin:music|set_tags', { key: musicEntry.key, edit })
    tagEdit.hidden = true
    if (!musicDetail.hidden) void showMusicDetail(musicEntry)
  } catch (error) {
    console.error(error)
  }
}

async function previewRename(): Promise<void> {
  const template = renameTemplate.value.trim()
  if (!template) return
  try {
    const items = await invoke<RenameItem[]>('plugin:music|rename_preview', { template })
    renameList.textContent = ''
    for (const item of items) {
      const li = document.createElement('li')
      li.textContent = `${item.oldName} → ${item.newName}`
      renameList.appendChild(li)
    }
    renameApplyBtn.hidden = items.length === 0
  } catch (error) {
    console.error(error)
  }
}

async function applyRename(): Promise<void> {
  const template = renameTemplate.value.trim()
  if (!template) return
  try {
    const notes = await invoke<string[]>('plugin:music|rename_apply', { template })
    await rescan()
    renameList.textContent = ''
    renameApplyBtn.hidden = true
    for (const note of notes) {
      const li = document.createElement('li')
      li.textContent = note
      renameList.appendChild(li)
    }
  } catch (error) {
    console.error(error)
  }
}

function hideMusicDetail(): void {
  musicDetail.hidden = true
}

async function openBook(entry: Entry): Promise<void> {
  try {
    await invoke('open_book', { key: entry.key })
  } catch (error) {
    console.error(error)
  }
}

async function openEntryInDefault(entry: Entry): Promise<void> {
  const media = splitNav(nav)!.media
  if (media === 'books') await invoke('open_book', { key: entry.key })
  else await invoke(`plugin:${media}|open_file`, { key: entry.key })
}

async function loadBreader(): Promise<void> {
  const status = await invoke<BreaderStatus>('breader_status')
  breaderStatus.textContent = status.found ? `Found: ${status.path}` : 'Not found'
  breaderPath.value = status.configured ?? ''
}

async function saveBreaderPath(): Promise<void> {
  const path = breaderPath.value.trim()
  await invoke('set_breader_path', { path: path || null })
  await loadBreader()
}

async function removeSource(id: string): Promise<void> {
  await invoke('remove_source', { id })
  await refreshSources()
}

async function addFolder(): Promise<void> {
  const path = await invoke<string | null>('pick_folder')
  if (path) {
    await invoke('add_source', { mediaType: splitNav(nav)!.media, path })
    await refreshSources()
  }
}

async function rescan(): Promise<void> {
  await invoke('rescan')
  await refreshSources()
}

async function addAction(): Promise<void> {
  const name = actionName.value.trim()
  const command = actionCommand.value.trim()
  const args = actionArgs.value.trim()
  if (!name || !command) return
  await invoke('add_action', { mediaType: splitNav(nav)!.media, name, command, args })
  actionName.value = ''
  actionCommand.value = ''
  actionArgs.value = ''
  await refreshActions()
}

async function removeAction(id: string): Promise<void> {
  await invoke('remove_action', { id })
  await refreshActions()
}

addFolderEl.addEventListener('click', () => void addFolder())
rescanEl.addEventListener('click', () => void rescan())
addActionForm.addEventListener('submit', (event) => {
  event.preventDefault()
  void addAction()
})

entriesEl.addEventListener('contextmenu', (event) => {
  const li = (event.target as HTMLElement).closest<HTMLElement>('li[data-key]')
  if (!li) return
  event.preventDefault()
  const entry = currentEntries.find((e) => e.key === li.dataset.key)
  if (entry) showContextMenu(entry, event.clientX, event.clientY)
})

ctxOpen.addEventListener('click', () => {
  if (openEntry) openEntryInDefault(openEntry).catch(console.error)
  hideContextMenu()
})

ctxDetails.addEventListener('click', () => {
  if (!openEntry) return
  const media = splitNav(nav)!.media
  if (media === 'video') void showVideoDetail(openEntry)
  else if (media === 'music') void showMusicDetail(openEntry)
  hideContextMenu()
})

ctxEditTags.addEventListener('click', () => {
  if (openEntry) void openTagEdit(openEntry)
})

document.addEventListener('click', (event) => {
  if (!contextMenu.hidden && !contextMenu.contains(event.target as Node)) hideContextMenu()
})

document.addEventListener('keydown', (event) => {
  if (event.code === 'Escape') hideContextMenu()
})

setTrayEl.addEventListener('change', () => {
  invoke('set_tray', { enabled: setTrayEl.checked }).catch(console.error)
})

setAutostartEl.addEventListener('change', () => {
  invoke('set_autostart', { enabled: setAutostartEl.checked }).catch(console.error)
})

videoOpen.addEventListener('click', () => {
  if (openEntry) openEntryInDefault(openEntry).catch(console.error)
})

videoClose.addEventListener('click', () => hideVideoDetail())
musicClose.addEventListener('click', () => hideMusicDetail())
tagEditCancel.addEventListener('click', () => {
  tagEdit.hidden = true
})
musicEdit.addEventListener('submit', (event) => {
  event.preventDefault()
  void saveTags()
})

renameForm.addEventListener('submit', (event) => {
  event.preventDefault()
  void previewRename()
})

renamePreviewBtn.addEventListener('click', () => void previewRename())

renameApplyBtn.addEventListener('click', () => void applyRename())

breaderForm.addEventListener('submit', (event) => {
  event.preventDefault()
  void saveBreaderPath()
})

show('video:library')
