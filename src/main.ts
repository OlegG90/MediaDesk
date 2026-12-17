import * as music from '@mediahub/ui-music'
import { newListState, type MediaType, type Page, type SectionView } from '@mediahub/ui-shared'
import * as video from '@mediahub/ui-video'
import { invoke } from '@tauri-apps/api/core'
import * as books from './books'

type NavId = `${MediaType}:${Page}` | 'system'

interface Settings {
  tray: boolean
  autostart: boolean
}

const byId = <T extends HTMLElement = HTMLElement>(id: string): T => document.getElementById(id) as T

const listState = newListState()
const sections: [MediaType, SectionView][] = [
  ['video', video.mount(byId('video'), { listState })],
  ['music', music.mount(byId('music'), { listState })],
  ['books', books.mount(byId('books'), { listState })],
]

const systemView = byId('system')
const setTrayEl = byId<HTMLInputElement>('set-tray')
const setAutostartEl = byId<HTMLInputElement>('set-autostart')
const navItems = document.querySelectorAll<HTMLButtonElement>('.side-item')

for (const head of document.querySelectorAll<HTMLButtonElement>('.section-head')) {
  const items = byId(head.getAttribute('aria-controls')!)
  head.addEventListener('click', () => {
    const open = head.getAttribute('aria-expanded') === 'true'
    head.setAttribute('aria-expanded', String(!open))
    items.hidden = open
  })
}

for (const item of navItems) {
  item.addEventListener('click', () => show(item.dataset.nav as NavId))
}

function show(nav: NavId): void {
  for (const item of navItems) item.classList.toggle('active', item.dataset.nav === nav)
  const [current, page] = nav.split(':')
  for (const [media, section] of sections) {
    if (media === current) section.show(page as Page)
    else section.hide()
  }
  systemView.hidden = nav !== 'system'
  if (nav === 'system') void loadSettings()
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

show('video:library')
