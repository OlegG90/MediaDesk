import { find, type IconName, type NavItem, openLibrary } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import type { HostedLibrary, LibraryFrame, LibraryPage } from 'book-reader/host'

const TEMPLATE = `
  <section class="held-view page" hidden></section>
  <iframe class="books-frame" title="Books" hidden></iframe>
`

/** Book Reader's page, built by `scripts/books-page.mjs`. */
const PAGE = '/books.html'

const ICONS: Record<string, IconName> = {
  recent: 'history',
  series: 'layers',
  removed: 'trash',
  catalogs: 'globe',
  settings: 'settings',
}

/** Book Reader's colours and shapes, by MediaHub's. */
const LOOK: Record<string, string> = {
  '--bg': '--layer',
  '--fg': '--text',
  '--surface': '--card',
  '--panel': '--flyout',
  '--accent': '--accent',
  '--accent-text': '--accent',
  '--danger': '--error',
  '--muted': '--text2',
  '--line': '--stroke',
  '--active': '--hover',
  '--shadow': '--shadow',
  '--radius-sm': '--radius',
  '--radius-md': '--radius',
  '--radius-lg': '--radius-large',
}

const toItem = ({ id, label }: LibraryPage): NavItem => ({ id, label, icon: ICONS[id] ?? 'books' })

/**
 * The Books section: Book Reader's library in a frame, opened on the first
 * visit. Books open in windows of their own.
 */
export class BooksSection {
  /** The pages until Book Reader names its own. */
  static readonly pages = [
    { id: 'recent', label: 'Continue reading' },
    { id: 'books', label: 'Books' },
    { id: 'series', label: 'Series' },
    { id: 'catalogs', label: 'Catalogs' },
    { id: 'settings', label: 'Settings' },
  ].map(toItem)

  private readonly element: HTMLElement
  private readonly onPages: (pages: NavItem[], shown: string) => void
  private page = ''
  private opening?: Promise<void>
  private library?: HostedLibrary

  /** `onPages` hears which pages there are, and which one shows. */
  constructor(element: HTMLElement, onPages: (pages: NavItem[], shown: string) => void) {
    element.innerHTML = TEMPLATE
    element.hidden = true
    this.element = element
    this.onPages = onPages
  }

  get hidden(): boolean {
    return this.element.hidden !== false
  }

  show(page: string): void {
    this.page = page
    this.element.hidden = false
    this.opening ??= this.open()
    this.library?.show(page)
  }

  hide(): void {
    this.element.hidden = true
  }

  private async open(): Promise<void> {
    const held = find(this.element, '.held-view')
    const library = {
      label: 'Books',
      open: () => invoke<string | null>('open_books'),
      takeOver: () => invoke('take_over_books'),
    }
    await openLibrary(held, library, (opened) => (held.hidden = opened))
    const frame = find<LibraryFrame>(this.element, 'iframe')
    frame.host = {
      window: getCurrentWindow(),
      pagesChanged: (pages, shown) => {
        // Until then it shows its first page, not the one chosen here.
        if (this.library && shown) this.page = shown
        this.onPages(pages.map(toItem), this.page)
      },
      ready: (opened) => {
        dress(frame)
        this.library = opened
        opened.show(this.page)
        frame.hidden = false
      },
    }
    frame.src = PAGE
  }
}

/** Gives the library in the frame MediaHub's look, light or dark after the system. */
function dress(frame: LibraryFrame): void {
  const page = frame.contentDocument!
  const style = page.createElement('style')
  page.head.append(style)
  const apply = (): void => {
    const look = getComputedStyle(document.documentElement)
    const colours = Object.entries(LOOK).map(([theirs, ours]) => `${theirs}: ${look.getPropertyValue(ours)} !important;`)
    const fonts = ['--font-body', '--font-heading'].map((font) => `${font}: ${look.fontFamily} !important;`)
    style.textContent = `:root { ${[...colours, ...fonts].join(' ')} }`
  }
  apply()
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', apply)
}
