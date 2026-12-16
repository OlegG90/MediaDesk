import { invoke } from '@tauri-apps/api/core'
import { formatDuration, formatSize } from './format'

type MediaType = 'video' | 'books' | 'music'
type NavId =
  | 'video'
  | 'books'
  | 'music'
  | 'settings:video'
  | 'settings:books'
  | 'settings:music'
  | 'settings:system'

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
  path: string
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

const NAV_LABELS: Record<NavId, string> = {
  video: 'Video',
  books: 'Books',
  music: 'Music',
  'settings:video': 'Video',
  'settings:books': 'Books',
  'settings:music': 'Music',
  'settings:system': 'System',
}

const LIBRARY_NAVS: NavId[] = ['video', 'books', 'music']

function mediaOf(nav: NavId): MediaType | null {
  switch (nav) {
    case 'video':
    case 'settings:video':
      return 'video'
    case 'books':
    case 'settings:books':
      return 'books'
    case 'music':
    case 'settings:music':
      return 'music'
    default:
      return null
  }
}

let nav: NavId = 'video'
let openEntry: Entry | null = null

const libraryView = document.getElementById('library-view')!
const sourcesView = document.getElementById('sources-view')!
const settingsView = document.getElementById('settings-view')!
const contentHead = document.getElementById('content-head')!
const entriesEl = document.getElementById('entries')!
const sourcesEl = document.getElementById('sources')!
const sourcesTitle = document.getElementById('sources-title')!
const addFolderEl = document.getElementById('add-folder') as HTMLButtonElement
const rescanEl = document.getElementById('rescan') as HTMLButtonElement
const setTrayEl = document.getElementById('set-tray') as HTMLInputElement
const setAutostartEl = document.getElementById('set-autostart') as HTMLInputElement
const videoDetail = document.getElementById('video-detail')!
const videoDetailTitle = document.getElementById('video-detail-title')!
const videoDetailRows = document.getElementById('video-detail-rows')!
const videoDetailStreams = document.getElementById('video-detail-streams')!
const videoOpen = document.getElementById('video-open') as HTMLButtonElement
const videoClose = document.getElementById('video-close') as HTMLButtonElement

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

function renderNav(): void {
  for (const item of document.querySelectorAll<HTMLButtonElement>('.side-item')) {
    item.classList.toggle('active', item.dataset.nav === nav)
  }
}

function show(next: NavId): void {
  nav = next
  const isLibrary = LIBRARY_NAVS.includes(next)
  const isSources = next.startsWith('settings:') && next !== 'settings:system'
  libraryView.hidden = !isLibrary
  sourcesView.hidden = !isSources
  settingsView.hidden = next !== 'settings:system'
  hideVideoDetail()
  renderNav()
  if (isLibrary) void refreshLibrary()
  else if (isSources) void refreshSources()
  else void loadSettings()
}

async function refreshLibrary(): Promise<void> {
  const media = mediaOf(nav)!
  const [sources, entries] = await Promise.all([
    invoke<Source[]>('sources'),
    invoke<Entry[]>('entries', { mediaType: media }),
  ])
  const mine = sources.filter((source) => source.mediaType === media)
  contentHead.textContent = `${NAV_LABELS[nav]} · ${mine.length} folder(s) · ${entries.length} file(s)`
  renderEntries(entries)
}

async function refreshSources(): Promise<void> {
  const media = mediaOf(nav)!
  const sources = await invoke<Source[]>('sources')
  const mine = sources.filter((source) => source.mediaType === media)
  sourcesTitle.textContent = `${NAV_LABELS[nav]} folders`
  renderSources(mine)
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

function renderEntries(entries: Entry[]): void {
  entriesEl.textContent = ''
  for (const entry of entries) {
    const li = document.createElement('li')
    if (mediaOf(nav) === 'video') {
      const button = document.createElement('button')
      button.type = 'button'
      button.className = 'entry'
      button.textContent = entry.name
      button.title = entry.path
      button.addEventListener('click', () => void showVideoDetail(entry))
      li.appendChild(button)
    } else {
      li.textContent = entry.name
      li.title = entry.path
    }
    entriesEl.appendChild(li)
  }
}

async function showVideoDetail(entry: Entry): Promise<void> {
  openEntry = entry
  videoDetailTitle.textContent = entry.name
  videoDetailRows.textContent = ''
  videoDetailStreams.textContent = ''
  try {
    const info = await invoke<VideoInfo>('video_info', { path: entry.path })
    const rows: [string, string][] = []
    if (info.container) rows.push(['Container', info.container])
    if (info.durationSecs != null) rows.push(['Duration', formatDuration(info.durationSecs)])
    if (info.sizeBytes != null) rows.push(['Size', formatSize(info.sizeBytes)])
    if (info.bitRate != null) rows.push(['Bitrate', `${Math.round(info.bitRate / 1000)} kbps`])
    for (const [label, value] of rows) {
      const dt = document.createElement('dt')
      dt.textContent = label
      const dd = document.createElement('dd')
      dd.textContent = value
      videoDetailRows.append(dt, dd)
    }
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

function hideVideoDetail(): void {
  videoDetail.hidden = true
  openEntry = null
}

async function removeSource(id: string): Promise<void> {
  await invoke('remove_source', { id })
  await refreshSources()
}

async function addFolder(): Promise<void> {
  const path = await invoke<string | null>('pick_folder')
  if (path) {
    await invoke('add_source', { mediaType: mediaOf(nav)!, path })
    await refreshSources()
  }
}

async function rescan(): Promise<void> {
  await invoke('rescan')
  await refreshSources()
}

addFolderEl.addEventListener('click', () => void addFolder())
rescanEl.addEventListener('click', () => void rescan())

setTrayEl.addEventListener('change', () => {
  invoke('set_tray', { enabled: setTrayEl.checked }).catch(console.error)
})

setAutostartEl.addEventListener('change', () => {
  invoke('set_autostart', { enabled: setAutostartEl.checked }).catch(console.error)
})

videoOpen.addEventListener('click', () => {
  if (openEntry) invoke('open_file', { path: openEntry.path }).catch(console.error)
})

videoClose.addEventListener('click', () => hideVideoDetail())

show('video')
