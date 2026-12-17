import { find, mountSection, type SectionView } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'

interface BreaderStatus {
  found: boolean
  path?: string
  configured?: string
}

const SETTINGS = `
  <h2>Book Reader</h2>
  <p class="breader-status muted"></p>
  <form class="inline-form" autocomplete="off">
    <input type="text" placeholder="Path to breader.exe (optional)" aria-label="Path to breader.exe" />
    <button type="submit">Save</button>
  </form>
`

/** Builds the Books section in `container`; it opens books in Book Reader. */
export function mount(container: HTMLElement): SectionView {
  const hint = document.createElement('p')
  hint.className = 'muted'
  hint.hidden = true
  hint.textContent = 'Book Reader not found. Put breader.exe next to MediaHub, or set its path in Books → Settings.'

  const settings = document.createElement('div')
  settings.innerHTML = SETTINGS
  const path = find<HTMLInputElement>(settings, 'input')
  find(settings, 'form').addEventListener('submit', (event) => {
    event.preventDefault()
    void savePath()
  })

  async function refreshStatus(): Promise<void> {
    const status = await invoke<BreaderStatus>('breader_status')
    hint.hidden = status.found
    find(settings, '.breader-status').textContent = status.found ? `Found: ${status.path}` : 'Not found'
    path.value = status.configured ?? ''
  }

  async function savePath(): Promise<void> {
    await invoke('set_breader_path', { path: path.value.trim() || null })
    await refreshStatus()
  }

  return mountSection(container, {
    media: 'books',
    label: 'Books',
    icon: 'books',
    nouns: { all: 'All books', one: 'book', many: 'books' },
    open: (entry) => void invoke('open_book', { key: entry.key }).catch(console.error),
    notice: hint,
    settings,
    onShow: (page) => {
      if (page !== 'catalogs') void refreshStatus()
    },
  })
}
