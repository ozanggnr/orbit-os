# M12b: Linux real-desktop checklist (manual verification in a VM or on hardware)

M12a proved what fakes, WSL2 and a virtual X server can prove. These steps need a real desktop session. Do them on
Ubuntu 24.04 with GNOME on Wayland, GNOME on X11, KDE Plasma and XFCE if you can; note the result per desktop.
Use a throwaway user account. Do not use your real Google account until step 5 passes with a test account.

Before you start: install the `.deb` or run the AppImage from a release draft or a local build
(`pnpm tauri build --bundles appimage,deb`). Check the SHA-256 value first.

## 1. First start
1. Start Orbit OS from the app menu. The first-run screen appears; the orbit draws behind or after it.
2. Log (`orbit.log` in the app data folder): one line "display backend ..." says `x11` on a Wayland session, and
   "ready" appears. Start with `ORBIT_DIAG=1` to get frame statistics in the log.
3. Start it a second time: the first instance comes to the front and no second copy runs.

## 2. Apps and launching
1. Your installed apps appear as planets with their icons (a missing icon shows a letter, never a broken image).
2. Click three apps: each starts. A `.desktop` file with `Terminal=true` does not appear.
3. Put a file `~/.local/share/applications/evil.desktop` with `Exec=sh -c "touch /tmp/orbit-pwned"` and `Name=Evil`:
   if you click it, `sh` is started as a plain program with those words as arguments; no text of yours is expanded by
   a shell. Check that `Exec=true; touch /tmp/orbit-pwned2` never creates `/tmp/orbit-pwned2`.
4. Open a link and a folder from a planet: the default browser and file manager open.

## 3. Window behavior on a real desktop
M12a-2 proved the island and the dock on a virtual X server with openbox: window type, flags, input hint, place, input
shape against the pointer, strut per dock mode, a maximized window above the strut, the window list and its ids, lock
and unlock, a screen size change. Do not repeat those one by one; look for what only a real desktop shows.
1. The main window floats and can be moved. With the experimental `desktop-bottom` setting it stays under other windows.
2. Island and dock on GNOME (Wayland through XWayland, and X11) and on KDE: they stay above other windows, are not in
   the taskbar or the dash, and do not steal focus. GNOME may ignore the UTILITY type for stacking; record it.
3. Dock in "always" mode on GNOME and KDE: maximized windows stop above it. If a desktop ignores the strut, record the
   desktop and version; the fallback would be the DOCK window type.
4. With a compositor: the island and the dock corners are transparent (no black or white box around the pill).
5. Several monitors: pointer on the second monitor, plug and unplug a monitor, change the scale (100 to 200 percent).
   The windows follow, and a window left on a removed monitor moves to the primary one.
6. Real suspend and resume, and a real screen lock (not `loginctl`): the polls slow down and come back once.
7. On a native Wayland session without XWayland (GNOME with XWayland switched off): the app starts, the dock shows
   pinned apps only, nothing crashes.

## 4. Keys
1. On X11: the default hotkey toggles the overlay.
2. On Wayland: bind `orbit-os --toggle-overlay` and `orbit-os --toggle-island` in the desktop's keyboard settings
   (`docs/LINUX.md`); both work from a cold session and do not start a second copy.

## 5. Google and the Secret Service
1. With GNOME Keyring or KWallet running: connect a test Google account, restart, still connected; disconnect.
2. Stop the keyring service (or use a session without one): Settings says "No secure storage is available" and the
   browser does not open. Check that no file under your home folder holds a token (search `~/.local/share` and
   `~/.config` for the word `refresh`; nothing from Orbit OS should match).

## 6. Autostart
1. Release build only. Turn it on in first-run or Settings: `~/.config/autostart/orbit-os.desktop` exists, `Exec` is
   the AppImage file (not `/tmp/.mount_...`) or the installed binary. Log out and in: it starts.
2. Turn it off: the file is gone. `orbit-os --cleanup` removes the file and the stored token.

## 7. Packages and updates
1. `.deb`: install, start, remove (`sudo apt remove orbit-os`); the menu entry and icon go away; your data stays.
2. AppImage: Settings > Check now with a newer draft published: it downloads, verifies and shows Restart to update.
3. `.deb` with a newer version available: the update line says to use the release page.

## 8. Memory and CPU (information, no gate yet)
Rest for three minutes and note private memory (`smem` or `ps_mem`) and CPU. Compare with the Windows figures in
the maintainers' handoff notes and decide in M12b which numbers become Linux gates.
