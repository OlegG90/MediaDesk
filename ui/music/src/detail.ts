import { find, formatDuration, renderError, renderRows, type Entry } from '@mediahub/ui-shared'
import { musicInfo } from './info'

const TEMPLATE = `
  <h3></h3>
  <dl></dl>
  <p class="lyrics muted"></p>
  <p>
    <button type="button" class="close">Close</button>
  </p>
`

/** The dialog with a track's tags, encoding and lyrics. */
export class MusicDetail {
  readonly element = document.createElement('section')

  constructor() {
    this.element.className = 'dialog music-detail'
    this.element.hidden = true
    this.element.innerHTML = TEMPLATE
    find(this.element, '.close').addEventListener('click', () => this.hide())
  }

  async show(entry: Entry): Promise<void> {
    find(this.element, 'h3').textContent = entry.name
    const details = find(this.element, 'dl')
    const lyrics = find(this.element, '.lyrics')
    details.textContent = ''
    lyrics.textContent = ''
    try {
      const info = await musicInfo(entry)
      const rows: [string, string][] = []
      if (info.title) rows.push(['Title', info.title])
      if (info.artist) rows.push(['Artist', info.artist])
      if (info.album) rows.push(['Album', info.album])
      if (info.track != null) rows.push(['Track', String(info.track)])
      if (info.codec) rows.push(['Codec', info.codec])
      if (info.durationSecs != null) rows.push(['Duration', formatDuration(info.durationSecs)])
      if (info.sampleRate != null) rows.push(['Sample rate', `${info.sampleRate} Hz`])
      if (info.channels != null) rows.push(['Channels', String(info.channels)])
      if (info.bitRate != null) rows.push(['Bitrate', `${Math.round(info.bitRate / 1000)} kbps`])
      renderRows(details, rows)
      if (info.lyrics) lyrics.textContent = info.lyrics
    } catch (error) {
      renderError(details, error)
    }
    this.element.hidden = false
  }

  hide(): void {
    this.element.hidden = true
  }
}
