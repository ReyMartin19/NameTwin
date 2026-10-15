import type { FileEntry } from '../types'

/** The badge a file row shows within its group. */
export type FileBadge = 'newest' | 'same-date' | null

/**
 * The badge each row of a group should show, keyed by file path.
 *
 * "Newest" is only honest when one file is strictly newer than every other. A
 * copy normally keeps the timestamp it was copied from, so the top date is
 * usually shared between the original and the copy. The tie is then broken by
 * size and then by path, and labelling that winner "Newest" would claim
 * something untrue about it, so every file holding the top date gets a neutral
 * "Same date" instead.
 *
 * The backend's `isNewest` flag is deliberately left as it is: it is the sort
 * winner, and it is what the CSV column reports.
 *
 * Returns an empty map for an empty group. A file below the top date gets no
 * entry, which the row reads as no badge.
 */
export function badgesFor(files: FileEntry[]): Map<string, FileBadge> {
  const badges = new Map<string, FileBadge>()
  if (files.length === 0) return badges

  // The top timestamp, found rather than assumed, so the result does not depend
  // on the caller having sorted the group. RFC 3339 UTC strings from the
  // backend compare correctly as plain text.
  let top = files[0].modifiedIso
  for (const file of files) {
    if (file.modifiedIso > top) top = file.modifiedIso
  }

  const tied = files.filter((file) => file.modifiedIso === top)
  const badge: FileBadge = tied.length > 1 ? 'same-date' : 'newest'

  for (const file of tied) badges.set(file.path, badge)
  return badges
}
