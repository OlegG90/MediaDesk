import { find, type Entry } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'
import { musicInfo } from './info'

/** The tags to write; a field left out stays as it is. */
interface TagEdit {
  title?: string
  artist?: string
  album?: string
  track?: number
  lyrics?: string
}

const TEMPLATE = `
  <h3></h3>
  <form autocomplete="off">
    <label>Title <input class="title" type="text" /></label>
    <label>Artist <input class="artist" type="text" /></label>
    <label>Album <input class="album" type="text" /></label>
    <label>Track <input class="track" type="number" /></label>
    <label class="stack">Lyrics <textarea class="lyrics" rows="4"></textarea></label>
    <p>
      <button type="submit" class="primary">Save</button>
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
    find(this.element, '.cancel').addEventListener('click', () => this.hide())
    find(this.element, 'form').addEventListener('submit', (event) => {
      event.preventDefault()
      void this.save()
    })
  }

  async show(entry: Entry): Promise<void> {
    this.entry = entry
    find(this.element, 'h3').textContent = entry.name
    try {
      const info = await musicInfo(entry)
      this.title.value = info.title ?? ''
      this.artist.value = info.artist ?? ''
      this.album.value = info.album ?? ''
      this.track.value = info.track != null ? String(info.track) : ''
      this.lyrics.value = info.lyrics ?? ''
    } catch (error) {
      console.error(error)
    }
    this.element.hidden = false
  }

  hide(): void {
    this.element.hidden = true
  }

  private async save(): Promise<void> {
    if (!this.entry) return
    const edit: TagEdit = {}
    if (this.title.value.trim()) edit.title = this.title.value.trim()
    if (this.artist.value.trim()) edit.artist = this.artist.value.trim()
    if (this.album.value.trim()) edit.album = this.album.value.trim()
    const track = Number(this.track.value)
    if (this.track.value !== '' && Number.isInteger(track) && track >= 0) edit.track = track
    if (this.lyrics.value.trim()) edit.lyrics = this.lyrics.value.trim()
    try {
      await invoke('plugin:music|set_tags', { key: this.entry.key, edit })
      this.hide()
      this.onSaved(this.entry)
    } catch (error) {
      console.error(error)
    }
  }
}
