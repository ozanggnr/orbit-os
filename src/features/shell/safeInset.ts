// Pure layout rule for the Desktop-mode taskbar-reveal safe inset (FIX-1, ADR-0039 addendum).
// Keeps bottom-edge interactive controls (CommandBar and orbit setup hints) clear of the Windows auto-hide
// taskbar reveal band only when Orbit covers the desktop and auto-hides the taskbar.
import type { SafeModeReason, WindowMode } from '../../ipc/generated';

export function needsTaskbarBottomInset(
  windowMode: WindowMode | undefined,
  hideTaskbar: boolean,
  safeMode: SafeModeReason | null | undefined,
): boolean {
  return hideTaskbar && safeMode == null && windowMode !== undefined && windowMode !== 'floating';
}
