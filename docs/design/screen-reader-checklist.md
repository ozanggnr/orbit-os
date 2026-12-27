# Screen-reader checklist (owner, about 20 minutes)

Run on a release build (`pnpm tauri build --no-bundle`, then start `src-tauri/target/release/orbit-os.exe`). Use Narrator (Win+Ctrl+Enter). NVDA is optional; the expected speech is the same apart from small wording differences. Speech below is what the accessibility tree gives; exact phrasing varies by screen reader and version. Mark each line pass or fail and note the actual speech on a fail.

Settings to set first: Settings, Dock, turn on "Show bottom dock"; Quick-jump hotkeys to "Ctrl + Alt + 0..9" (slot 0 then focuses the dock). Island hotkey is the one shown in Settings.

## 1. Orbit (3 minutes)

| Step | Action | Expected speech |
|---|---|---|
| 1.1 | Press the orbit hotkey. | The orbit window opens; focus lands on the planets list: "Planets, list" (or "listbox"), then the first planet, for example "Build, favorites, badge 1, urgent". |
| 1.2 | Press Down, Up. | Each planet read as "<name>, <orbit>", plus "badge N" or "urgent" when set. No window titles or paths. |
| 1.3 | Press Enter on a planet. | The app launches or focuses. |
| 1.4 | Press Shift+F10 (or the context-menu key) on a planet. | "menu", first item, for example "Open". Esc closes it and focus returns to the same planet. |

## 2. Palette (3 minutes)

| Step | Action | Expected speech |
|---|---|---|
| 2.1 | From the planets list press `/`. | "Search planets, edit, search". |
| 2.2 | Type a letter. | After a pause: "N results" (or "No matching planets"). |
| 2.3 | Press Down. | The selected result is read, "selected". |
| 2.4 | Press Shift+Enter. | "menu" with the first action; Esc returns to the search box. |
| 2.5 | Press Esc twice. | The palette closes and focus is on the planets list again ("Planets"). |

## 3. Settings (3 minutes)

| Step | Action | Expected speech |
|---|---|---|
| 3.1 | Open Settings from the gear button. | The Settings heading and navigation; the current section is announced as "current". |
| 3.2 | Tab through one section. | Every control has a name and state: switches "on/off", the select "collapsed", segmented controls with the chosen value "pressed" or "selected". |
| 3.3 | Press Back. | Focus returns to the planets list. |

## 4. Island (4 minutes)

| Step | Action | Expected speech |
|---|---|---|
| 4.1 | Press the island hotkey. | "Orbit island, <time>" button, or the expanded panel with the selected tab, for example "Workbench, tab, selected, 1 of 5". |
| 4.2 | Press Left and Right. | The next tab is read with its position; the panel content follows. |
| 4.3 | Tab into the panel. | The first control of the tab is read. The island must not close while you do this, even if the mouse is elsewhere. |
| 4.4 | Press Esc. | The island collapses. |
| 4.5 | Open the Notes tab, add a note, mark a todo done. | Changes are visible in the tree; errors are announced as alerts. |

## 5. Dock (4 minutes)

| Step | Action | Expected speech |
|---|---|---|
| 5.1 | Press Ctrl+Alt+0. | The dock takes the keyboard; the first item is read, for example "Code, running, 2 windows" (name and state only). |
| 5.2 | Press Right, Left, Home, End. | Items are read and focus wraps. |
| 5.3 | Press Enter on an item with several windows. | A card opens; its first "Focus ..." button is read. Esc closes the card and returns to the item. |
| 5.4 | Press Shift+F10 on an item. | "menu", first item "Open" (or similar). Down moves; Esc closes only the menu. |
| 5.5 | Press Esc once more. | The dock lets go; the previous app has the keyboard again. |

## 6. Notices (2 minutes)

| Step | Action | Expected speech |
|---|---|---|
| 6.1 | Trigger a notice (for example turn the dock off in Settings, or Settings, Google, Connect with no network). | Polite announcement of the title and description. |
| 6.2 | Do not touch the keyboard; wait 10 s. | A neutral notice disappears for mouse users; if you used the keyboard last it stays until dismissed ("Dismiss notification, button"). Errors always stay. |

## 7. Forced colors (1 minute)

Turn on Settings, Accessibility, Contrast themes, "Night sky" or "Desert", then open the orbit, the island and the dock. Expect: system colors everywhere, a flat background with no galaxy, visible focus rings, all text readable. Turn the theme off again afterwards.
