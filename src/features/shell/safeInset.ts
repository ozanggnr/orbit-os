// Pure layout rule for the Desktop-mode bottom inset (FIX-1, ADR-0039 addendum; reversed in UI-9a).
// While Orbit hides the Windows taskbar nothing can cover the bottom edge, so there is no inset. When the owner
// turned the taskbar toggle off in desktop mode, the taskbar sits over the bottom of the screen and the
// bottom-edge controls (CommandBar and orbit setup hints) are kept clear of it.
import type { SafeModeReason, WindowMode } from '../../ipc/generated';

export function needsTaskbarBottomInset(
  windowMode: WindowMode | undefined,
  hideTaskbar: boolean,
  safeMode: SafeModeReason | null | undefined,
): boolean {
  return !hideTaskbar && safeMode == null && windowMode !== undefined && windowMode !== 'floating';
}
