import { useEffect, useState } from 'react';
import { minuteClock } from './minuteClock';

/** `Date.now()` as of the last full minute. Re-renders once a minute, and not at all in between. */
export function useMinuteNow(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => minuteClock.subscribe(setNow), []);
  return now;
}
