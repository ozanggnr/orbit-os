// UI-4 real bottom dock surface (?surface=dock, ADR-0024, ADR-0026):
// code-split away from PixiJS, lazy icon loading, cosine-squared hover magnification,
// 300ms triangle-aim window-list card hysteresis, drag-reorder pins, role=toolbar keyboard nav.
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { DragEvent, KeyboardEvent, MouseEvent, ReactElement } from 'react';
import { ipc } from '../../ipc/client';
import type { DockAppGroup, DockSnapshot, DockVisualState, Motion, Theme } from '../../ipc/generated';
import { AppWindow, Battery, BatteryCharging } from '../../ui/icons';
import { appMonogram } from '../../ui/monogram';
import { useAppearance, useReducedMotion } from '../../ui/styles';
import { DockCard } from './DockCard';
import { DockContextMenu } from './DockContextMenu';
import {
  CARD_AIM_DWELL_MS,
  CARD_CLOSE_GRACE_MS,
  DOCK_GAP_DIP,
  computeDockWidthLayout,
  computeMagnification,
  createCardHoverState,
  moveToolbarIndex,
  reorderPins,
  stepCardHover,
} from './dockMath';
import type { AimRect, CardHoverState } from './dockMath';
import { AppImage } from '../../shared/appImage/AppImage';
import { dockIconBytes } from './useDockIcons';
import styles from './Dock.module.css';

interface DockPrefs {
  readonly magnification: boolean;
  readonly showBattery: boolean;
  readonly reducedMotion: boolean;
}

const DEFAULT_PREFS: DockPrefs = {
  magnification: true,
  showBattery: true,
  reducedMotion: false,
};

function useDockData(): {
  readonly snapshot: DockSnapshot;
  readonly dockState: DockVisualState;
  readonly workAreaWidthDip: number;
  readonly prefs: DockPrefs;
  readonly inputFocused: boolean;
  readonly setSnapshot: (next: DockSnapshot) => void;
} {
  const [theme, setTheme] = useState<Theme>('system');
  const [motion, setMotion] = useState<Motion>('system');
  const [snapshot, setSnapshot] = useState<DockSnapshot>({ items: [], separatorIndex: null, battery: null });
  const [dockState, setDockState] = useState<DockVisualState>('visible');
  const [workAreaWidthDip, setWorkAreaWidthDip] = useState<number>(() => window.innerWidth || 1280);
  const [dockToggles, setDockToggles] = useState<{ readonly magnification: boolean; readonly showBattery: boolean }>({
    magnification: DEFAULT_PREFS.magnification,
    showBattery: DEFAULT_PREFS.showBattery,
  });
  /** Rust gave the dock keyboard focus (the slot 0 hotkey or a click on the thin hint). */
  const [inputFocused, setInputFocused] = useState(false);

  useAppearance(theme, motion);
  const reducedMotion = useReducedMotion();
  const prefs = useMemo<DockPrefs>(
    () => ({
      magnification: dockToggles.magnification,
      showBattery: dockToggles.showBattery,
      reducedMotion,
    }),
    [dockToggles.magnification, dockToggles.showBattery, reducedMotion],
  );

  useEffect(() => {
    let active = true;
    const unsubs: (() => void)[] = [];
    const applySettings = (v: {
      theme: Theme;
      motion: Motion;
      dockMagnification: boolean;
      dockShowBattery: boolean;
    }): void => {
      if (!active) return;
      setTheme(v.theme);
      setMotion(v.motion);
      setDockToggles({ magnification: v.dockMagnification, showBattery: v.dockShowBattery });
    };
    const track = (promise: Promise<() => void>): void => {
      void promise
        .then((fn) => {
          if (active) unsubs.push(fn);
          else fn();
        })
        .catch(() => undefined);
    };

    track(ipc.events.onSettingsChanged((res) => { if (res.ok) applySettings(res.value.values); }));
    track(
      ipc.events.onDockState((res) => {
        if (!active || !res.ok) return;
        setDockState(res.value.state);
        setInputFocused(res.value.inputFocused);
        setWorkAreaWidthDip(res.value.workAreaWidthDip);
      }),
    );
    track(
      ipc.events.onDockSnapshot((res) => {
        if (active && res.ok) setSnapshot(res.value);
      }),
    );
    void ipc.settings.get().then((res) => { if (res.ok) applySettings(res.value.values); });
    void ipc.dock.snapshot().then((res) => { if (active && res.ok) setSnapshot(res.value); });

    return () => {
      active = false;
      for (const fn of unsubs) fn();
    };
  }, []);

  return { snapshot, dockState, workAreaWidthDip, prefs, inputFocused, setSnapshot };
}

interface DockItemButtonProps {
  readonly item: DockAppGroup;
  readonly index: number;
  readonly activeTabStop: boolean;
  readonly scale: number;
  readonly cellDip: number;
  readonly isDragging: boolean;
  readonly isDropTarget: boolean;
  readonly setRef: (el: HTMLButtonElement | null) => void;
  /** `keyboard` is true when Enter or Space caused the click, so focus can follow into what it opens. */
  readonly onClick: (keyboard: boolean) => void;
  /** From the mouse (`contextmenu`) and from the keyboard (the menu key, Shift+F10). */
  readonly onContextMenu: (e: { preventDefault: () => void }) => void;
  readonly onMouseMove: (e: MouseEvent<HTMLButtonElement>) => void;
  readonly onFocus: () => void;
  readonly onDragStart: (e: DragEvent<HTMLButtonElement>) => void;
  readonly onDragOver: (e: DragEvent<HTMLButtonElement>) => void;
  readonly onDrop: (e: DragEvent<HTMLButtonElement>) => void;
  readonly onDragEnd: () => void;
}

function DockItemButton({
  item,
  activeTabStop,
  scale,
  cellDip,
  isDragging,
  isDropTarget,
  setRef,
  onClick,
  onContextMenu,
  onMouseMove,
  onFocus,
  onDragStart,
  onDragOver,
  onDrop,
  onDragEnd,
}: DockItemButtonProps): ReactElement {
  const statusSuffix = item.active
    ? ', active'
    : item.running
      ? `, ${item.windows.length} window${item.windows.length === 1 ? '' : 's'}`
      : '';
  const mono = appMonogram(item.label);
  const monogramEl = (
    <span
      className={styles['monogram']}
      data-letters={mono.letters}
      data-tone={mono.tone}
      aria-hidden="true"
    />
  );
  return (
    <div className={styles['itemSlot']} style={{ width: `${cellDip}px` }}>
      <button
        ref={setRef}
        type="button"
        className={styles['itemBtn']}
        data-testid={`dock-item-${item.key}`}
        data-active={item.active}
        data-running={item.running}
        data-pinned={item.pinned}
        data-dragging={isDragging}
        data-drop-target={isDropTarget}
        aria-label={`${item.label}${statusSuffix}`}
        title={item.label}
        tabIndex={activeTabStop ? 0 : -1}
        draggable={item.pinned}
        style={scale !== 1 ? { transform: `scale(${scale})` } : undefined}
        onClick={(event) => onClick(event.detail === 0)}
        onContextMenu={onContextMenu}
        onKeyDown={(event) => {
          // The toolkit turns these keys into a contextmenu event on its own on most platforms, WebKit under
          // automation does not; handling the key here makes the menu reachable the same way everywhere.
          if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) onContextMenu(event);
        }}
        onMouseMove={onMouseMove}
        onFocus={onFocus}
        onDragStart={onDragStart}
        onDragOver={onDragOver}
        onDrop={onDrop}
        onDragEnd={onDragEnd}
      >
        {item.iconKey ? (
          <AppImage
            source="app"
            id={item.iconKey}
            loadBytes={dockIconBytes}
            size={24}
            className={styles['itemIcon']}
            placeholder={monogramEl}
          />
        ) : (
          monogramEl
        )}
      </button>
      <span
        className={styles['indicator']}
        data-running={item.running}
        data-active={item.active}
        aria-hidden="true"
      />
    </div>
  );
}

export function DockApp(): ReactElement {
  const { snapshot, dockState, workAreaWidthDip, prefs, inputFocused, setSnapshot } = useDockData();
  const [pointerX, setPointerX] = useState<number | null>(null);
  const [focusedIndex, setFocusedIndex] = useState(0);
  const [hoverCard, setHoverCard] = useState<CardHoverState>(() => createCardHoverState());
  const [menuKey, setMenuKey] = useState<string | null>(null);
  const [menuAnchorX, setMenuAnchorX] = useState<number>(480);
  const [dragKey, setDragKey] = useState<string | null>(null);
  const [dropKey, setDropKey] = useState<string | null>(null);

  const barRef = useRef<HTMLDivElement | null>(null);
  const cardRef = useRef<HTMLDivElement | null>(null);
  const btnRefs = useRef<Record<string, HTMLButtonElement | null>>({});
  const hoverTimerRef = useRef<number | null>(null);
  /** Set when the keyboard opened the window card, so focus moves into it once it is on screen. */
  const cardFocusPending = useRef(false);

  const showBattery = prefs.showBattery && snapshot.battery !== null;
  const layout = useMemo(
    () =>
      computeDockWidthLayout(
        snapshot.items.length,
        snapshot.separatorIndex !== null,
        showBattery,
        workAreaWidthDip,
      ),
    [snapshot.items.length, snapshot.separatorIndex, showBattery, workAreaWidthDip],
  );

  const centersX = useMemo(() => {
    const pitch = layout.cellDip + DOCK_GAP_DIP;
    return snapshot.items.map((_, idx) => 8 + idx * pitch + layout.cellDip / 2);
  }, [snapshot.items, layout.cellDip]);

  const magnification = useMemo(
    () =>
      computeMagnification(
        centersX,
        pointerX,
        layout.cellDip + DOCK_GAP_DIP,
        prefs.magnification && dragKey === null,
        prefs.reducedMotion,
      ),
    [centersX, pointerX, layout.cellDip, prefs.magnification, prefs.reducedMotion, dragKey],
  );

  const openGroup = useMemo(
    () => snapshot.items.find((i) => i.key === hoverCard.openGroupId && i.windows.length > 0) ?? null,
    [snapshot.items, hoverCard.openGroupId],
  );
  const menuGroup = useMemo(
    () => snapshot.items.find((i) => i.key === menuKey) ?? null,
    [snapshot.items, menuKey],
  );

  // The keyboard hotkey hands the dock the keyboard; the toolbar then needs a focused item to work with.
  useEffect(() => {
    if (!inputFocused || dockState === 'thin' || document.activeElement !== document.body) return;
    const stop = snapshot.items[Math.min(focusedIndex, snapshot.items.length - 1)];
    if (stop) btnRefs.current[stop.key]?.focus();
  }, [inputFocused, dockState, snapshot.items, focusedIndex]);

  useEffect(() => {
    if (openGroup === null) {
      cardFocusPending.current = false;
      return;
    }
    if (!cardFocusPending.current) return;
    cardFocusPending.current = false;
    cardRef.current?.querySelector('button')?.focus();
  }, [openGroup]);

  useEffect(() => {
    void ipc.dock.setInteraction(openGroup !== null || menuGroup !== null, dragKey !== null, layout.barWidthDip);
  }, [openGroup, menuGroup, dragKey, layout.barWidthDip]);

  const scheduleHoverTick = useCallback((delayMs: number): void => {
    if (hoverTimerRef.current !== null) window.clearTimeout(hoverTimerRef.current);
    hoverTimerRef.current = window.setTimeout(() => {
      hoverTimerRef.current = null;
      setHoverCard((prev) => stepCardHover(prev, { type: 'tick', nowMs: performance.now() }));
    }, delayMs);
  }, []);

  useEffect(() => {
    return () => {
      if (hoverTimerRef.current !== null) window.clearTimeout(hoverTimerRef.current);
    };
  }, []);

  const readOpenCardRect = (): AimRect | null => {
    const rect = cardRef.current?.getBoundingClientRect();
    return rect ? { left: rect.left, right: rect.right, bottom: rect.bottom } : null;
  };

  const buttonCenterViewportX = (key: string): number => {
    const rect = btnRefs.current[key]?.getBoundingClientRect();
    return rect ? Math.round(rect.left + rect.width / 2) : Math.round(window.innerWidth / 2);
  };

  const handleItemActivate = (item: DockAppGroup): void => {
    setMenuKey(null);
    if (item.windows.length === 1 && item.windows[0]) {
      setHoverCard(createCardHoverState());
      void ipc.dock.focusWindow(item.windows[0].id);
      return;
    }
    if (item.windows.length > 1) {
      const cx = buttonCenterViewportX(item.key);
      setHoverCard((prev) =>
        prev.openGroupId === item.key
          ? createCardHoverState()
          : stepCardHover(prev, {
              type: 'open-immediate',
              groupId: item.key,
              anchorX: cx,
              anchorY: window.innerHeight - 28,
            }),
      );
      return;
    }
    if (item.planetId) void ipc.dock.launch(item.key);
  };

  /** Closes the menu and puts focus back on the item that opened it. */
  const closeMenu = (): void => {
    const key = menuKey;
    setMenuKey(null);
    if (key !== null) btnRefs.current[key]?.focus();
  };

  /** Esc closes the topmost layer only: the menu, then the window card, then the dock hands focus back. */
  const handleEscape = (event: KeyboardEvent<HTMLDivElement>): void => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    if (menuKey !== null) {
      closeMenu();
    } else if (openGroup !== null) {
      const key = openGroup.key;
      setHoverCard(createCardHoverState());
      btnRefs.current[key]?.focus();
    } else {
      void ipc.dock.blurInput();
    }
  };

  const handleToolbarKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    const count = snapshot.items.length;
    if (count === 0) return;
    let nextIdx: number | null = null;
    if (event.key === 'ArrowRight') nextIdx = moveToolbarIndex(focusedIndex, 1, count);
    else if (event.key === 'ArrowLeft') nextIdx = moveToolbarIndex(focusedIndex, -1, count);
    else if (event.key === 'Home') nextIdx = 0;
    else if (event.key === 'End') nextIdx = count - 1;
    if (nextIdx !== null) {
      event.preventDefault();
      setFocusedIndex(nextIdx);
      const nextItem = snapshot.items[nextIdx];
      if (nextItem) btnRefs.current[nextItem.key]?.focus();
    }
  };

  const handleBarMouseMove = (event: MouseEvent<HTMLDivElement>): void => {
    const rect = barRef.current?.getBoundingClientRect();
    if (!rect) return;
    setPointerX(event.clientX - rect.left);
  };

  const handleBarMouseLeave = (): void => {
    setPointerX(null);
    setHoverCard((prev) => stepCardHover(prev, { type: 'leave-all', nowMs: performance.now() }));
    scheduleHoverTick(CARD_CLOSE_GRACE_MS);
  };

  const handleItemHover = (item: DockAppGroup, event: MouseEvent<HTMLButtonElement>): void => {
    if (menuKey !== null || dragKey !== null) return;
    setHoverCard((prev) =>
      stepCardHover(prev, {
        type: 'hover-item',
        groupId: item.key,
        hasWindows: item.windows.length > 0,
        pointerX: event.clientX,
        pointerY: event.clientY,
        openCardRect: readOpenCardRect(),
        nowMs: performance.now(),
      }),
    );
    scheduleHoverTick(CARD_AIM_DWELL_MS);
  };

  const handleDropOnPin = (targetKey: string): void => {
    if (!dragKey || dragKey === targetKey) {
      setDragKey(null);
      setDropKey(null);
      return;
    }
    const pinnedKeys = snapshot.items.filter((i) => i.pinned).map((i) => i.key);
    const nextPins = reorderPins(pinnedKeys, dragKey, targetKey);
    setDragKey(null);
    setDropKey(null);
    if (nextPins !== pinnedKeys) {
      void ipc.dock.reorder([...nextPins]).then((res) => {
        if (res.ok) setSnapshot(res.value);
      });
    }
  };

  const activeTabStopIdx = Math.min(focusedIndex, Math.max(snapshot.items.length - 1, 0));

  return (
    <div
      className={styles['surface']}
      data-testid="dock-surface"
      data-dock-state={dockState}
      onKeyDown={handleEscape}
      onClick={(e) => {
        if (e.target === e.currentTarget) {
          setMenuKey(null);
          setHoverCard(createCardHoverState());
        }
      }}
    >
      {openGroup && menuGroup === null ? (
        <DockCard
          group={openGroup}
          leftPx={hoverCard.anchorX ?? Math.round(workAreaWidthDip / 2)}
          cardRef={cardRef}
          onMouseEnter={() => {
            if (hoverTimerRef.current !== null) window.clearTimeout(hoverTimerRef.current);
            setHoverCard((prev) => stepCardHover(prev, { type: 'enter-card' }));
          }}
          onMouseLeave={() => {
            setHoverCard((prev) => stepCardHover(prev, { type: 'leave-all', nowMs: performance.now() }));
            scheduleHoverTick(CARD_CLOSE_GRACE_MS);
          }}
          onFocusWindow={(windowId) => {
            setHoverCard(createCardHoverState());
            void ipc.dock.focusWindow(windowId);
          }}
          onCloseWindow={(windowId) => {
            void ipc.dock.closeWindow(windowId);
          }}
        />
      ) : null}

      {menuGroup ? (
        <DockContextMenu
          group={menuGroup}
          leftPx={menuAnchorX}
          onOpen={() => {
            closeMenu();
            void ipc.dock.launch(menuGroup.key);
          }}
          onTogglePin={() => {
            closeMenu();
            const call = menuGroup.pinned ? ipc.dock.unpin(menuGroup.key) : ipc.dock.pin(menuGroup.key);
            void call.then((res) => { if (res.ok) setSnapshot(res.value); });
          }}
          onCloseApp={() => {
            closeMenu();
            void ipc.dock.closeApp(menuGroup.key);
          }}
        />
      ) : null}

      {dockState === 'thin' ? (
        <button
          type="button"
          className={styles['thinHint']}
          data-testid="dock-thin-hint"
          aria-label="Reveal dock"
          onClick={() => void ipc.dock.focusInput()}
        />
      ) : (
        <div className={styles['dockWrap']}>
          <div
            ref={barRef}
            role="toolbar"
            aria-label="Orbit dock"
            data-testid="dock-bar"
            data-scrollable={layout.scrollable}
            className={styles['dockBar']}
            style={
              magnification.swellDip > 0
                ? { paddingTop: `${4 + magnification.swellDip}px` }
                : undefined
            }
            onMouseMove={handleBarMouseMove}
            onMouseLeave={handleBarMouseLeave}
            onKeyDown={handleToolbarKeyDown}
          >
            {snapshot.items.length === 0 ? (
              <div className={styles['emptyBox']} data-testid="dock-empty">
                <AppWindow size={16} aria-hidden="true" />
                <span className={styles['emptyTitle']}>Dock is empty</span>
                <span className={styles['emptyHint']}>
                  Right-click an open app to keep it, or manage pins in Settings → Dock.
                </span>
              </div>
            ) : (
              snapshot.items.map((item, idx) => (
                <Fragment key={item.key}>
                  {snapshot.separatorIndex === idx ? (
                    <span className={styles['separator']} role="separator" aria-orientation="vertical" />
                  ) : null}
                  <DockItemButton
                    item={item}
                    index={idx}
                    activeTabStop={idx === activeTabStopIdx}
                    scale={magnification.scales[idx] ?? 1}
                    cellDip={layout.cellDip}
                    isDragging={dragKey === item.key}
                    isDropTarget={dropKey === item.key && dragKey !== item.key}
                    setRef={(el) => {
                      btnRefs.current[item.key] = el;
                    }}
                    onClick={(keyboard) => {
                      cardFocusPending.current = keyboard;
                      handleItemActivate(item);
                    }}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      setHoverCard(createCardHoverState());
                      setMenuAnchorX(buttonCenterViewportX(item.key));
                      setMenuKey((prev) => (prev === item.key ? null : item.key));
                    }}
                    onMouseMove={(e) => handleItemHover(item, e)}
                    onFocus={() => {
                      setFocusedIndex(idx);
                      void ipc.dock.focusInput();
                    }}
                    onDragStart={(e) => {
                      if (!item.pinned) return;
                      setHoverCard(createCardHoverState());
                      setMenuKey(null);
                      setDragKey(item.key);
                      e.dataTransfer.effectAllowed = 'move';
                      e.dataTransfer.setData('text/plain', item.key);
                    }}
                    onDragOver={(e) => {
                      if (!item.pinned || !dragKey) return;
                      e.preventDefault();
                      e.dataTransfer.dropEffect = 'move';
                      if (dropKey !== item.key) setDropKey(item.key);
                    }}
                    onDrop={(e) => {
                      e.preventDefault();
                      if (item.pinned) handleDropOnPin(item.key);
                    }}
                    onDragEnd={() => {
                      setDragKey(null);
                      setDropKey(null);
                    }}
                  />
                </Fragment>
              ))
            )}

            {showBattery && snapshot.battery ? (
              <>
                <span className={styles['separator']} role="separator" aria-orientation="vertical" />
                <div
                  className={styles['battery']}
                  data-testid="dock-battery"
                  data-charging={snapshot.battery.charging}
                  aria-label={`Battery ${snapshot.battery.percent} percent${snapshot.battery.charging ? ', charging' : ''}`}
                >
                  {snapshot.battery.charging ? (
                    <BatteryCharging size={16} aria-hidden="true" />
                  ) : (
                    <Battery size={16} aria-hidden="true" />
                  )}
                  <span>{snapshot.battery.percent}%</span>
                </div>
              </>
            ) : null}
          </div>
        </div>
      )}
    </div>
  );
}
