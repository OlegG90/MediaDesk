import './style.css'
import { mountSection, type SectionView } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'
import { videoDetails } from './detail'
import { NameSettings, RenameDialog } from './rename'

/** Builds the Video section in `container`. */
export function mount(container: HTMLElement): SectionView {
  const rename = new RenameDialog(() => view.rescan())
  const names = new NameSettings()
  const view = mountSection(container, {
    media: 'video',
    label: 'Video',
    icon: 'video',
    nouns: { all: 'All videos', one: 'video', many: 'videos' },
    open: (entry) => void invoke('plugin:video|open_file', { key: entry.key }).catch(console.error),
    details: videoDetails,
    menu: [{ label: 'Rename…', run: (entry) => rename.show(entry.name, [entry]), mediaOnly: true }],
    folderMenu: [{ label: 'Rename files…', run: (folder, entries) => rename.show(`the files in ${folder}`, entries) }],
    settings: names.element,
    onShow: () => {
      rename.hide()
      void names.load()
    },
  })
  container.append(rename.element)
  return view
}
