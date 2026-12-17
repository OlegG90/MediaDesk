import { invoke } from '@tauri-apps/api/core'
import { ContextMenu, type MenuItem } from './context-menu'
import { find } from './dom'
import { FileList, newListState, type ListState } from './list'
import { SectionSettings, sourcesOf } from './settings'
import type { Entry, MediaType } from './types'

export type Page = 'library' | 'catalogs' | 'settings'

/** What a shell may pass when it mounts a section. */
export interface MountOptions {
  /** Shared by the sections of one window, so they all list files the same way. */
  listState?: ListState
}

/** What makes a section its own. */
interface SectionOptions extends MountOptions {
  media: MediaType
  label: string
  /** A click on a file. */
  select: (entry: Entry) => void
  /** The menu's own items, above the custom actions. */
  menu: MenuItem[]
  /** Markup above the file list. */
  notice?: HTMLElement
  /** Markup below the folders and actions in the settings. */
  settings?: HTMLElement
  /** Runs each time a page is shown, before it loads. */
  onShow?: (page: Page) => void
}

/** A mounted section, as the shell drives it. */
export interface SectionView {
  show(page: Page): void
  hide(): void
  /** Rescans every folder, for a section that changed files itself. */
  rescan(): Promise<void>
}

const TEMPLATE = `
  <div class="library-view">
    <header class="content-head"></header>
    <div class="list"></div>
  </div>
  <section class="catalogs-view">
    <h3 class="catalogs-title"></h3>
    <p class="muted">Online catalogs are not implemented yet.</p>
  </section>
  <section class="settings-view">
    <div class="common"></div>
  </section>
`

/** Builds a section's pages in `container`, hidden until one is shown. */
export function mountSection(container: HTMLElement, options: SectionOptions): SectionView {
  const { media, label } = options
  container.innerHTML = TEMPLATE
  container.hidden = true
  const pages: [Page, HTMLElement][] = [
    ['library', find(container, '.library-view')],
    ['catalogs', find(container, '.catalogs-view')],
    ['settings', find(container, '.settings-view')],
  ]
  const head = find(container, '.content-head')
  if (options.notice) head.after(options.notice)
  if (options.settings) find(container, '.settings-view').append(options.settings)
  find(container, '.catalogs-title').textContent = `${label} catalogs`

  const menu = new ContextMenu(container, media, options.menu)
  const settings = new SectionSettings(find(container, '.common'), media, label)
  const list = new FileList(find(container, '.list'), {
    state: options.listState ?? newListState(),
    onSelect: options.select,
    onContextMenu: (entry, x, y) => menu.show(entry, x, y),
  })

  async function refreshLibrary(): Promise<void> {
    list.syncToolbar()
    const [sources, entries] = await Promise.all([sourcesOf(media), invoke<Entry[]>('entries', { mediaType: media })])
    head.textContent = `${label} · ${sources.length} folder(s) · ${entries.length} file(s)`
    list.show(entries, sources)
  }

  return {
    show(page) {
      container.hidden = false
      for (const [name, element] of pages) element.hidden = name !== page
      menu.hide()
      options.onShow?.(page)
      if (page === 'library') void refreshLibrary()
      else if (page === 'settings') void settings.refresh()
    },
    hide() {
      container.hidden = true
    },
    rescan: () => settings.rescan(),
  }
}
