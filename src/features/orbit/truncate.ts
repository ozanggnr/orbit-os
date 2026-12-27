// Display-only text shortening for places CSS cannot do it: an ellipsis in the middle of a string.
// The full text always stays available to the caller (tooltip and accessible name).

const ELLIPSIS = '\u2026';
/** Share of the kept characters taken from the start; the tail keeps the part of a branch name that tells it apart. */
const HEAD_SHARE = 0.55;
const MIN_ELLIDED_CHARS = 3;

/**
 * Shortens `value` to at most `maxChars` characters by replacing the middle with an ellipsis.
 * Counts code points, so a surrogate pair is never split. Returns `value` unchanged when it already fits.
 */
export function middleEllipsis(value: string, maxChars: number): string {
  const chars = Array.from(value);
  if (chars.length <= maxChars) return value;
  if (maxChars < MIN_ELLIDED_CHARS) return chars.slice(0, Math.max(0, maxChars)).join('');
  const keep = maxChars - 1;
  const head = Math.ceil(keep * HEAD_SHARE);
  const tail = keep - head;
  return `${chars.slice(0, head).join('')}${ELLIPSIS}${chars.slice(chars.length - tail).join('')}`;
}
