import './style.css'
import { mountSection, type Entry, type MountOptions, type SectionView } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'
import { MusicDetail } from './detail'
import { RenameForm } from './rename'
import { TagEditor } from './tag-editor'

/** Builds the Music section in `container`. */
export function mount(container: HTMLElement, options: MountOptions = {}): SectionView {
  const open = (entry: Entry): void => void invoke('plugin:music|open_file', { key: entry.key }).catch(console.error)
  const detail = new MusicDetail()
  const showDetail = (entry: Entry): void => void detail.show(entry)
  const tags = new TagEditor((entry) => {
    if (!detail.element.hidden) showDetail(entry)
  })
  const rename = new RenameForm(() => view.rescan())
  const view = mountSection(container, {
    ...options,
    media: 'music',
    label: 'Music',
    select: showDetail,
    menu: [
      { label: 'Open', run: open },
      { label: 'Details', run: showDetail },
      { label: 'Edit tags…', run: (entry) => void tags.show(entry) },
    ],
    settings: rename.element,
    onShow: () => {
      detail.hide()
      tags.hide()
    },
  })
  container.append(detail.element, tags.element)
  return view
}
