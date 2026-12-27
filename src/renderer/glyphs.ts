// Maps a glyph id from the wire IconRef ("orbit", "arrow-left") to the export name of the UI icon set.

/** "arrow-left" -> "ArrowLeft", "orbit" -> "Orbit". Already-Pascal names pass through. */
export function glyphExportName(id: string): string {
  return id
    .split(/[-_\s]+/)
    .filter((part) => part !== '')
    .map((part) => `${part.charAt(0).toUpperCase()}${part.slice(1)}`)
    .join('');
}
