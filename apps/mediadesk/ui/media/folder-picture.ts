import { invoke } from '@tauri-apps/api/core'
import { el } from '../shared/dom'

/** Windows' own folder icon, small and large, once it is read. */
let pictures: { small: string; large: string } | undefined

/** Reads Windows' folder icon; tells whether it could. */
export async function readFolderPictures(): Promise<boolean> {
  try {
    const [small, large] = await Promise.all([false, true].map((large) => invoke<ArrayBuffer>('folder_icon', { large })))
    pictures = { small: address(small), large: address(large) }
    return true
  } catch {
    // The line icon stays.
    return false
  }
}

/** Windows' folder icon, large for the icons view; none until it is read. */
export function folderPicture(large: boolean): HTMLImageElement | undefined {
  if (!pictures) return undefined
  const picture = el('img', 'folder-picture')
  picture.src = large ? pictures.large : pictures.small
  picture.alt = ''
  return picture
}

/** An image address for square RGBA pixels. */
function address(buffer: ArrayBuffer): string {
  const pixels = new Uint8ClampedArray(buffer)
  const size = Math.sqrt(pixels.length / 4)
  const canvas = el('canvas')
  canvas.width = canvas.height = size
  canvas.getContext('2d')?.putImageData(new ImageData(pixels, size, size), 0, 0)
  return canvas.toDataURL()
}
