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

/** A duration in seconds as `m:ss` or `h:mm:ss`. */
export function formatDuration(secs: number): string {
  if (!Number.isFinite(secs) || secs < 0) return '—'
  const total = Math.round(secs)
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  const pad = (n: number) => String(n).padStart(2, '0')
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`
}
