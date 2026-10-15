import assert from 'node:assert/strict'
import test from 'node:test'
import { badgesFor } from './badge.ts'
import type { FileEntry } from '../types'

/** A file with just the fields the helper reads. */
function file(path: string, modifiedIso: string): FileEntry {
  return {
    name: path.split('\\').pop() ?? path,
    path,
    folder: 'C:\\x',
    ext: 'xlsx',
    kind: 'excel',
    modifiedIso,
    sizeBytes: 10,
    isNewest: false,
  }
}

test('no files means no badges', () => {
  assert.equal(badgesFor([]).size, 0)
})

test('one file strictly newer than the rest is the newest', () => {
  const older = file('C:\\a.xlsx', '2024-01-01T00:00:00Z')
  const newest = file('C:\\b.xlsx', '2024-03-01T00:00:00Z')

  const badges = badgesFor([newest, older])
  assert.equal(badges.get(newest.path), 'newest')
  assert.equal(badges.get(older.path), undefined, 'the older file gets no badge')
})

test('a single file in a group is the newest', () => {
  const only = file('C:\\a.xlsx', '2024-01-01T00:00:00Z')
  assert.equal(badgesFor([only]).get(only.path), 'newest')
})

test('a tie on the top date is reported as the same date for every tied file', () => {
  // An untouched copy keeps the original's timestamp, which is the common case.
  const original = file('C:\\main\\a.xlsx', '2024-03-01T00:00:00Z')
  const copy = file('C:\\batch\\a (1).xlsx', '2024-03-01T00:00:00Z')
  const older = file('C:\\main\\b.xlsx', '2024-01-01T00:00:00Z')

  const badges = badgesFor([original, copy, older])
  assert.equal(badges.get(original.path), 'same-date')
  assert.equal(badges.get(copy.path), 'same-date')
  assert.equal(badges.get(older.path), undefined, 'the older file gets no badge')
  assert.equal(
    [...badges.values()].includes('newest'),
    false,
    'nothing claims to be newest when the top date is shared',
  )
})

test('three files tied on the top date all report the same date', () => {
  const files = [
    file('C:\\a.xlsx', '2024-03-01T00:00:00Z'),
    file('C:\\b.xlsx', '2024-03-01T00:00:00Z'),
    file('C:\\c.xlsx', '2024-03-01T00:00:00Z'),
  ]

  const badges = badgesFor(files)
  for (const f of files) assert.equal(badges.get(f.path), 'same-date')
})

test('a tie below a strictly newer file does not affect the newest', () => {
  const newest = file('C:\\a.xlsx', '2024-05-01T00:00:00Z')
  const tiedOlder1 = file('C:\\b.xlsx', '2024-01-01T00:00:00Z')
  const tiedOlder2 = file('C:\\c.xlsx', '2024-01-01T00:00:00Z')

  const badges = badgesFor([newest, tiedOlder1, tiedOlder2])
  assert.equal(badges.get(newest.path), 'newest')
  assert.equal(badges.get(tiedOlder1.path), undefined)
  assert.equal(badges.get(tiedOlder2.path), undefined)
})

test('the top date is found even when the group is not sorted', () => {
  // The backend sorts, but the helper should not depend on it.
  const older = file('C:\\a.xlsx', '2024-01-01T00:00:00Z')
  const newest = file('C:\\b.xlsx', '2024-03-01T00:00:00Z')

  const badges = badgesFor([older, newest])
  assert.equal(badges.get(newest.path), 'newest')
  assert.equal(badges.get(older.path), undefined)
})

test('a tie is still a tie when the group arrives unsorted', () => {
  const original = file('C:\\main\\a.xlsx', '2024-03-01T00:00:00Z')
  const copy = file('C:\\batch\\a (1).xlsx', '2024-03-01T00:00:00Z')

  const badges = badgesFor([copy, original])
  assert.equal(badges.get(copy.path), 'same-date')
  assert.equal(badges.get(original.path), 'same-date')
})

test('every file in an all-tied group is marked', () => {
  const files = [
    file('C:\\a.xlsx', '2024-03-01T00:00:00Z'),
    file('C:\\b.xlsx', '2024-03-01T00:00:00Z'),
  ]
  assert.equal(badgesFor(files).size, 2)
})
