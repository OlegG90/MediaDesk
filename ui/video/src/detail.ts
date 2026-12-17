import { find, formatDuration, formatSize, renderError, renderRows, type Entry } from '@mediahub/ui-shared'
import { invoke } from '@tauri-apps/api/core'
import { streamText, type StreamInfo } from './stream'

interface VideoInfo {
  container?: string
  durationSecs?: number
  sizeBytes?: number
  bitRate?: number
  streams: StreamInfo[]
}

const TEMPLATE = `
  <h3></h3>
  <dl></dl>
  <ul class="streams"></ul>
  <p>
    <button type="button" class="open primary">Open</button>
    <button type="button" class="close">Close</button>
  </p>
`

/** The dialog with a video's container, codecs and tracks. */
export class VideoDetail {
  readonly element = document.createElement('section')
  private entry: Entry | null = null

  constructor(open: (entry: Entry) => void) {
    this.element.className = 'dialog video-detail'
    this.element.hidden = true
    this.element.innerHTML = TEMPLATE
    find(this.element, '.open').addEventListener('click', () => {
      if (this.entry) open(this.entry)
    })
    find(this.element, '.close').addEventListener('click', () => this.hide())
  }

  async show(entry: Entry): Promise<void> {
    this.entry = entry
    find(this.element, 'h3').textContent = entry.name
    const details = find(this.element, 'dl')
    const streams = find(this.element, '.streams')
    details.textContent = ''
    streams.textContent = ''
    try {
      const info = await invoke<VideoInfo>('plugin:video|video_info', { key: entry.key })
      const rows: [string, string][] = []
      if (info.container) rows.push(['Container', info.container])
      if (info.durationSecs != null) rows.push(['Duration', formatDuration(info.durationSecs)])
      if (info.sizeBytes != null) rows.push(['Size', formatSize(info.sizeBytes)])
      if (info.bitRate != null) rows.push(['Bitrate', `${Math.round(info.bitRate / 1000)} kbps`])
      renderRows(details, rows)
      for (const stream of info.streams) {
        const li = document.createElement('li')
        li.textContent = streamText(stream)
        streams.append(li)
      }
    } catch (error) {
      renderError(details, error)
    }
    this.element.hidden = false
  }

  hide(): void {
    this.element.hidden = true
  }
}
