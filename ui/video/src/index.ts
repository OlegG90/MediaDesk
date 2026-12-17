import './style.css'
import { mountSection, type Entry, type MountOptions, type SectionView } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'
import { VideoDetail } from './detail'

/** Builds the Video section in `container`. */
export function mount(container: HTMLElement, options: MountOptions = {}): SectionView {
  const open = (entry: Entry): void => void invoke('plugin:video|open_file', { key: entry.key }).catch(console.error)
  const detail = new VideoDetail(open)
  const showDetail = (entry: Entry): void => void detail.show(entry)
  const view = mountSection(container, {
    ...options,
    media: 'video',
    label: 'Video',
    select: showDetail,
    menu: [
      { label: 'Open', run: open },
      { label: 'Details', run: showDetail },
    ],
    onShow: () => detail.hide(),
  })
  container.append(detail.element)
  return view
}
