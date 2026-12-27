// Icon byte loader for the UI-4 bottom dock. Passed to the shared `AppImage` component (UI-8a, ADR-0038)
// so the dock, window card, active-app pill, orbit and pickers all share the same path and onError fallback.
import { ipc } from '../../ipc/client';

export async function dockIconBytes(key: string): Promise<Uint8Array<ArrayBuffer> | null> {
  const res = await ipc.icons.get(key);
  return res.ok && res.value.byteLength > 0 ? res.value : null;
}
