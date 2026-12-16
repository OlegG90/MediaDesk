import { invoke } from '@tauri-apps/api/core'
import { formatDuration, formatSize } from './format'

type MediaType = 'video' | 'books' | 'music'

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

const SECTIONS: { type: MediaType; label: string }[] = [
  { type: 'video', label: 'Video' },
  { type: 'books', label: 'Books' },
  { type: 'music', label: 'Music' },
]

let current: MediaType = 'video'
let view: 'library' | 'settings' = 'library'
let openEntry: Entry | null = null

const sectionsEl = document.getElementById('sections')!
const settingsNav = document.getElementById('settings-nav') as HTMLButtonElement
const contentHead = document.getElementById('content-head')!
const addForm = document.getElementById('add-source') as HTMLFormElement
const addPath = document.getElementById('add-path') as HTMLInputElement
const sourcesEl = document.getElementById('sources')!
const entriesEl = document.getElementById('entries')!
const rescanEl = document.getElementById('rescan')!
const settingsView = document.getElementById('settings-view')!
const setTrayEl = document.getElementById('set-tray') as HTMLInputElement
const setAutostartEl = document.getElementById('set-autostart') as HTMLInputElement
const videoDetail = document.getElementById('video-detail')!
const videoDetailTitle = document.getElementById('video-detail-title')!
const videoDetailRows = document.getElementById('video-detail-rows')!
const videoDetailStreams = document.getElementById('video-detail-streams')!
const videoOpen = document.getElementById('video-open') as HTMLButtonElement
const videoClose = document.getElementById('video-close') as HTMLButtonElement

function renderSections(): void {
  sectionsEl.textContent = ''
  for (const section of SECTIONS) {
    const li = document.createElement('li')
    const button = document.createElement('button')
    button.type = 'button'
    button.textContent = section.label
    button.classList.toggle('active', view === 'library' && section.type === current)
    button.addEventListener('click', () => void select(section.type))
    li.appendChild(button)
    sectionsEl.appendChild(li)
  }
  settingsNav.classList.toggle('active', view === 'settings')
}

function showLibrary(): void {
  view = 'library'
  settingsView.hidden = true
  contentHead.hidden = false
  addForm.hidden = false
  sourcesEl.hidden = false
  entriesEl.hidden = false
  hideVideoDetail()
  renderSections()
}

function showSettings(): void {
  view = 'settings'
  contentHead.hidden = true
  addForm.hidden = true
  sourcesEl.hidden = true
  entriesEl.hidden = true
  settingsView.hidden = false
  hideVideoDetail()
  renderSections()
  void loadSettings()
}

async function select(type: MediaType): Promise<void> {
  current = type
  showLibrary()
  await refresh()
}

async function refresh(): Promise<void> {
  const [sources, entries] = await Promise.all([
    invoke<Source[]>('sources'),
    invoke<Entry[]>('entries', { mediaType: current }),
  ])
  const mine = sources.filter((source) => source.mediaType === current)
  const label = SECTIONS.find((section) => section.type === current)!.label
  contentHead.textContent = `${label} · ${mine.length} folder(s) · ${entries.length} file(s)`
  renderSources(mine)
  renderEntries(entries)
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
    if (current === 'video') {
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
  await refresh()
}

async function addSource(path: string): Promise<void> {
  await invoke('add_source', { mediaType: current, path })
  addPath.value = ''
  await refresh()
}

async function rescan(): Promise<void> {
  await invoke('rescan')
  await refresh()
}

settingsNav.addEventListener('click', () => showSettings())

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

addForm.addEventListener('submit', (event) => {
  event.preventDefault()
  const path = addPath.value.trim()
  if (!path) return
  void addSource(path)
})

rescanEl.addEventListener('click', () => {
  void rescan()
})

renderSections()
void refresh()
