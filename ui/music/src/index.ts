import './style.css'
import { mountSection, type SectionView } from '@mediahub/ui-shared'
import { musicDetails } from './detail'
import { RenameForm } from './rename'
import { TagEditor } from './tag-editor'

/** Builds the Music section in `container`. */
export function mount(container: HTMLElement): SectionView {
  const rename = new RenameForm(() => view.rescan())
  const tags = new TagEditor((entry) => view.reloadDetails(entry))
  const view = mountSection(container, {
    media: 'music',
    label: 'Music',
    icon: 'music',
    nouns: { all: 'All tracks', one: 'track', many: 'tracks' },
    details: musicDetails,
    menu: [{ label: 'Edit tags…', run: (entry) => void tags.show(entry), mediaOnly: true }],
    settings: rename.element,
    onShow: () => tags.hide(),
  })
  container.append(tags.element)
  return view
}
