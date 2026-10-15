/** The internal prefix Windows prepends to a canonicalised path. */
const DEVICE_PREFIX = '\\\\?\\'

/** The network-path form that prefix can wrap: `\\?\UNC\server\share`. */
const UNC_PREFIX = 'UNC\\'

/**
 * Removes the internal `\\?\` prefix from a path for display.
 *
 * `std::fs::canonicalize` returns device paths, so a folder the user picked as
 * `C:\test2\batch` reaches the UI as `\\?\C:\test2\batch`. That prefix is an
 * implementation detail of the Win32 layer and only gets in the way on screen.
 * `\\?\UNC\server\share` is the same idea for a network location, and taking the
 * prefix off leaves the ordinary `\\server\share`.
 *
 * Display only. The path used for Open file, Show in folder and Copy path, and
 * the path written to the CSV, stay exactly as the filesystem reported them.
 */
export function displayPath(path: string): string {
  if (!path.startsWith(DEVICE_PREFIX)) return path

  const rest = path.slice(DEVICE_PREFIX.length)
  // A bare `\\?\` has nothing to show; better to show nothing than to mangle it.
  if (rest.length === 0) return path

  if (rest.slice(0, UNC_PREFIX.length).toUpperCase() === UNC_PREFIX) {
    return `\\\\${rest.slice(UNC_PREFIX.length)}`
  }
  return rest
}
