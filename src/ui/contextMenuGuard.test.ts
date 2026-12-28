// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { cancelNativeContextMenu, installContextMenuGuard } from './contextMenuGuard';

function rightClick(target: EventTarget): MouseEvent {
  const event = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
  target.dispatchEvent(event);
  return event;
}

describe('installContextMenuGuard', () => {
  it('cancels the native menu anywhere in the document of a release build', () => {
    const remove = installContextMenuGuard(document, false);
    const canvas = document.body.appendChild(document.createElement('canvas'));
    expect(rightClick(canvas).defaultPrevented).toBe(true);
    expect(rightClick(document.body).defaultPrevented).toBe(true);
    remove();
    canvas.remove();
  });

  it('installs nothing in a development build, so the browser menu stays available', () => {
    const remove = installContextMenuGuard(document, true);
    expect(rightClick(document.body).defaultPrevented).toBe(false);
    remove();
  });

  it('stops cancelling once removed', () => {
    const remove = installContextMenuGuard(document, false);
    remove();
    expect(rightClick(document.body).defaultPrevented).toBe(false);
  });

  it('is installed once per window kind: the same guard serves the main, island and dock documents', () => {
    for (const surface of ['main', 'island', 'dock']) {
      const frame = document.implementation.createHTMLDocument(surface);
      const remove = installContextMenuGuard(frame, false);
      expect(rightClick(frame.body).defaultPrevented).toBe(true);
      remove();
    }
  });

  it('reports whether it cancelled the event', () => {
    const event = new MouseEvent('contextmenu', { cancelable: true });
    expect(cancelNativeContextMenu(event)).toBe(true);
    expect(cancelNativeContextMenu(event)).toBe(false);
  });
});
