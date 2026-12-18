import './style.css'
import { mountSection, type Entry, type SectionView } from '@mediahub/ui-shared'
import { videoDetails } from './detail'
import { NameSettings, RenameDialog } from './rename'

/**
 * Builds the Video section in `container`. An app with the agent gives `ask`,
 * which opens it for the files; `what` says which they are.
 */
export function mount(container: HTMLElement, ask?: (what: string, entries: Entry[]) => void): SectionView {
  const rename = new RenameDialog(() => view.rescan())
  const names = new NameSettings()
  const view = mountSection(container, {
    media: 'video',
    label: 'Video',
    icon: 'video',
    nouns: { all: 'All videos', one: 'video', many: 'videos' },
    details: videoDetails,
    menu: [
      { label: 'Rename…', run: (entry) => rename.show(entry.name, [entry]), mediaOnly: true },
      ...(ask ? [{ label: 'Ask the agent…', run: (entry: Entry) => ask(entry.name, [entry]), mediaOnly: true }] : []),
    ],
    folderMenu: [
      { label: 'Rename files…', run: (folder, entries) => rename.show(`the files in ${folder}`, entries) },
      ...(ask ? [{ label: 'Ask the agent…', run: ask }] : []),
    ],
    settings: names.element,
    onShow: () => {
      rename.hide()
      void names.load()
    },
  })
  container.append(rename.element)
  return view
}
