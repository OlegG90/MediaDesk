/** A human-readable file size, e.g. `1.5 MB`. */
export function formatSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '—'
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  let value = bytes
  let i = 0
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024
    i += 1
  }
  const rounded = Number.isInteger(value) ? String(value) : value.toFixed(1)
  return `${rounded} ${units[i]}`
}
