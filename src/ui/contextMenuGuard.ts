// Keeps the browser-style context menu out of every Orbit window (UI-9a). In a release build the native menu is
// also switched off in the webview itself (Rust, `watchdog_runtime::default_context_menu_allowed`); this is the
// second layer. It only cancels the default action: Orbit's own handlers still run, and nothing is copied.

/** Cancels the default action of a `contextmenu` event. Returns true when it did. */
export function cancelNativeContextMenu(event: Pick<Event, 'preventDefault' | 'defaultPrevented'>): boolean {
  if (event.defaultPrevented) return false;
  event.preventDefault();
  return true;
}

/**
 * Installs the guard on the document, in the capture phase so a page element cannot get ahead of it.
 * A development build keeps the browser menu (inspect element), so it installs nothing.
 * Returns the function that removes the guard again.
 */
export function installContextMenuGuard(target: Document, isDevelopmentBuild: boolean): () => void {
  if (isDevelopmentBuild) return () => undefined;
  const listener = (event: Event): void => {
    cancelNativeContextMenu(event);
  };
  target.addEventListener('contextmenu', listener, { capture: true });
  return () => target.removeEventListener('contextmenu', listener, { capture: true });
}
