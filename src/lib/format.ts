/** Formats a byte count for display, e.g. 1536 -> "1.5 KB". */
export function formatSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return ''
  if (bytes < 1024) return `${bytes} B`
  const units = ['KB', 'MB', 'GB', 'TB']
  let value = bytes / 1024
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit += 1
  }
  const rounded = value >= 100 ? Math.round(value) : Math.round(value * 10) / 10
  return `${rounded} ${units[unit]}`
}

/** Formats a count with thousands separators, e.g. 1240 -> "1,240". */
export function formatCount(value: number): string {
  return new Intl.NumberFormat().format(value)
}

/**
 * Formats an RFC 3339 timestamp for display. Returns an em dash when the
 * timestamp is missing or unparseable.
 */
export function formatDate(iso: string): string {
  if (!iso) return '—'
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return '—'
  return date.toLocaleString(undefined, {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  })
}

/**
 * A short, human relative age such as "2 months ago", shown under the exact
 * date. Returns an empty string when the timestamp is missing or unparseable, so
 * the caller can leave the line out entirely.
 */
export function formatRelative(iso: string): string {
  if (!iso) return ''
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return ''
  const seconds = Math.round((date.getTime() - Date.now()) / 1000)
  const abs = Math.abs(seconds)
  const units: [Intl.RelativeTimeFormatUnit, number][] = [
    ['year', 31536000],
    ['month', 2592000],
    ['week', 604800],
    ['day', 86400],
    ['hour', 3600],
    ['minute', 60],
  ]
  const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: 'auto' })
  for (const [unit, size] of units) {
    if (abs >= size) return rtf.format(Math.round(seconds / size), unit)
  }
  return 'just now'
}

/**
 * Shortens a long path by removing the middle, keeping the drive and the
 * final segments, which are the parts that identify the file.
 */
export function truncateMiddle(text: string, maxLength = 64): string {
  if (text.length <= maxLength) return text
  const head = Math.ceil((maxLength - 1) / 2)
  const tail = Math.floor((maxLength - 1) / 2)
  return `${text.slice(0, head)}…${text.slice(text.length - tail)}`
}

/** The final path segment, used for compact folder chips. */
export function lastSegment(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, '')
  const match = trimmed.match(/([^\\/]+)$/)
  return match ? match[1] : trimmed
}
