import assert from 'node:assert/strict'
import test from 'node:test'
import { displayPath } from './displayPath.ts'

test('leaves a plain path alone', () => {
  assert.equal(displayPath('C:\\test2\\batch'), 'C:\\test2\\batch')
  assert.equal(displayPath('C:\\'), 'C:\\')
  assert.equal(displayPath('\\\\server\\share\\folder'), '\\\\server\\share\\folder')
  assert.equal(displayPath('relative\\path'), 'relative\\path')
  assert.equal(displayPath(''), '')
})

test('strips the device prefix from a drive path', () => {
  assert.equal(displayPath('\\\\?\\C:\\test2\\batch'), 'C:\\test2\\batch')
  assert.equal(displayPath('\\\\?\\C:\\'), 'C:\\')
  assert.equal(displayPath('\\\\?\\D:\\a b\\c.xlsx'), 'D:\\a b\\c.xlsx')
})

test('turns a device UNC path back into a normal network path', () => {
  assert.equal(displayPath('\\\\?\\UNC\\server\\share'), '\\\\server\\share')
  assert.equal(displayPath('\\\\?\\UNC\\server\\share\\batch'), '\\\\server\\share\\batch')
})

test('handles the UNC marker in any case', () => {
  assert.equal(displayPath('\\\\?\\unc\\server\\share'), '\\\\server\\share')
  assert.equal(displayPath('\\\\?\\Unc\\server\\share'), '\\\\server\\share')
})

test('strips the prefix from other device paths without mangling them', () => {
  // Volume and device paths are unusual, but the prefix still comes off.
  assert.equal(displayPath('\\\\?\\Volume{01234567-89ab}\\\\x'), 'Volume{01234567-89ab}\\\\x')
  assert.equal(displayPath('\\\\?\\GLOBALROOT\\Device\\Harddisk'), 'GLOBALROOT\\Device\\Harddisk')
})

test('keeps a bare prefix and leaves unrelated paths untouched', () => {
  // Nothing to show, so nothing is invented.
  assert.equal(displayPath('\\\\?\\'), '\\\\?\\')
  // Only a leading prefix is removed, never one in the middle.
  assert.equal(displayPath('C:\\share\\\\?\\x'), 'C:\\share\\\\?\\x')
  assert.equal(displayPath('//?/C:/test2'), '//?/C:/test2')
})

test('is idempotent', () => {
  const once = displayPath('\\\\?\\C:\\test2\\batch')
  assert.equal(displayPath(once), once)
})
