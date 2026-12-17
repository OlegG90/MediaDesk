import { mountSection, type SectionView } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'
import { videoDetails } from './detail'

/** Builds the Video section in `container`. */
export function mount(container: HTMLElement): SectionView {
  return mountSection(container, {
    media: 'video',
    label: 'Video',
    icon: 'video',
    nouns: { all: 'All videos', one: 'video', many: 'videos' },
    open: (entry) => void invoke('plugin:video|open_file', { key: entry.key }).catch(console.error),
    details: videoDetails,
  })
}
