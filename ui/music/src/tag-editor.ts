import { find, type Entry } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'
import { musicInfo, type MusicInfo } from './info'

/** The tags to write; a field left out stays as it is. */
interface TagEdit {
  title?: string
  artist?: string
  album?: string
  track?: number
  lyrics?: string
}

const TEMPLATE = `
  <h2></h2>
  <form autocomplete="off">
    <label>Title <input class="title" type="text" /></label>
    <label>Artist <input class="artist" type="text" /></label>
    <label>Album <input class="album" type="text" /></label>
    <label>Track <input class="track" type="number" /></label>
    <label class="stack">Lyrics <textarea class="lyrics" rows="4"></textarea></label>
    <p class="error" hidden></p>
    <p class="dialog-buttons">
      <button type="submit" class="save primary">Save</button>
      <button type="button" class="cancel">Cancel</button>
    </p>
  </form>
`

/** The dialog that edits a track's tags. */
export class TagEditor {
  readonly element = document.createElement('section')
  private readonly onSaved: (entry: Entry) => void
  private readonly title: HTMLInputElement
  private readonly artist: HTMLInputElement
  private readonly album: HTMLInputElement
  private readonly track: HTMLInputElement
  private readonly lyrics: HTMLTextAreaElement
  private readonly error: HTMLElement
  private readonly saveButton: HTMLButtonElement
  /** The file being edited, or loading; null when the dialog is closed. */
  private entry: Entry | null = null

  constructor(onSaved: (entry: Entry) => void) {
    this.onSaved = onSaved
    this.element.className = 'dialog tag-edit'
    this.element.hidden = true
    this.element.innerHTML = TEMPLATE
    this.title = find<HTMLInputElement>(this.element, '.title')
    this.artist = find<HTMLInputElement>(this.element, '.artist')
    this.album = find<HTMLInputElement>(this.element, '.album')
    this.track = find<HTMLInputElement>(this.element, '.track')
    this.lyrics = find<HTMLTextAreaElement>(this.element, '.lyrics')
    this.error = find(this.element, '.error')
    this.saveButton = find<HTMLButtonElement>(this.element, '.save')
    find(this.element, '.cancel').addEventListener('click', () => this.hide())
    find(this.element, 'form').addEventListener('submit', (event) => {
      event.preventDefault()
      void this.save()
    })
  }

  async show(entry: Entry): Promise<void> {
    // Closed while loading: the fields still hold the last file's tags.
    this.hide()
    this.entry = entry
    let info: MusicInfo = {}
    let error = ''
    try {
      info = await musicInfo(entry)
    } catch (e) {
      error = String(e)
    }
    // Closed, or opened for another file, in the meantime.
    if (this.entry !== entry) return
    find(this.element, 'h2').textContent = entry.name
    this.title.value = info.title ?? ''
    this.artist.value = info.artist ?? ''
    this.album.value = info.album ?? ''
    this.track.value = info.track != null ? String(info.track) : ''
    this.lyrics.value = info.lyrics ?? ''
    this.error.textContent = error
    this.error.hidden = !error
    this.saveButton.disabled = error !== ''
    this.element.hidden = false
  }

  hide(): void {
    this.entry = null
    this.element.hidden = true
  }

  private async save(): Promise<void> {
    const { entry } = this
    if (!entry) return
    const edit: TagEdit = {}
    if (this.title.value.trim()) edit.title = this.title.value.trim()
    if (this.artist.value.trim()) edit.artist = this.artist.value.trim()
    if (this.album.value.trim()) edit.album = this.album.value.trim()
    const track = Number(this.track.value)
    if (this.track.value !== '' && Number.isInteger(track) && track >= 0) edit.track = track
    if (this.lyrics.value.trim()) edit.lyrics = this.lyrics.value.trim()
    try {
      await invoke('plugin:music|set_tags', { key: entry.key, edit })
      if (this.entry === entry) this.hide()
      this.onSaved(entry)
    } catch (error) {
      console.error(error)
    }
  }
}
