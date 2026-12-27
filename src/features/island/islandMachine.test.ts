import { describe, expect, it } from 'vitest';
import {
  accumulateWheelStep,
  createIslandMachineState,
  deriveVisualState,
  groupWorkbenchPlanets,
  keepIslandContent,
  CONTENT_GRACE_MS,
  moveTabIndex,
  noteTitleFromBody,
  selectAgendaEvents,
  stepIsland,
  transitionMode,
} from './islandMachine';

describe('islandMachine', () => {
  it('keeps tab content while expanded and drops it after the grace period', () => {
    expect(keepIslandContent(true, null, 0)).toBe(true);
    expect(keepIslandContent(false, null, 0)).toBe(false);
    expect(keepIslandContent(false, 1_000, 1_000 + CONTENT_GRACE_MS - 1)).toBe(true);
    expect(keepIslandContent(false, 1_000, 1_000 + CONTENT_GRACE_MS)).toBe(false);
  });
  it('transitions idle -> collapsed -> expanded at 250ms and collapses at 350ms outside', () => {
    let state = createIslandMachineState();
    expect(deriveVisualState(state)).toBe('idle');

    state = stepIsland(state, { type: 'pointer-enter', nowMs: 100 });
    expect(deriveVisualState(state)).toBe('collapsed');
    state = stepIsland(state, { type: 'tick', nowMs: 349 });
    expect(deriveVisualState(state)).toBe('collapsed');
    state = stepIsland(state, { type: 'tick', nowMs: 350 });
    expect(deriveVisualState(state)).toBe('expanded');

    // Boundary jitter: brief exit (< 350ms) and re-entry stays expanded.
    state = stepIsland(state, { type: 'pointer-leave', nowMs: 400 });
    state = stepIsland(state, { type: 'tick', nowMs: 650 });
    expect(deriveVisualState(state)).toBe('expanded');
    state = stepIsland(state, { type: 'pointer-enter', nowMs: 680 });
    state = stepIsland(state, { type: 'tick', nowMs: 1200 });
    expect(deriveVisualState(state)).toBe('expanded');

    // Leaving for >= 350ms collapses to idle.
    state = stepIsland(state, { type: 'pointer-leave', nowMs: 1300 });
    state = stepIsland(state, { type: 'tick', nowMs: 1649 });
    expect(deriveVisualState(state)).toBe('expanded');
    state = stepIsland(state, { type: 'tick', nowMs: 1650 });
    expect(deriveVisualState(state)).toBe('idle');
  });

  it('prevents oscillation after Esc until pointer exits and re-enters', () => {
    let state = createIslandMachineState();
    state = stepIsland(state, { type: 'pointer-enter', nowMs: 0 });
    state = stepIsland(state, { type: 'tick', nowMs: 250 });
    state = stepIsland(state, { type: 'escape', pointerInside: true });
    expect(deriveVisualState(state)).toBe('idle');

    state = stepIsland(state, { type: 'pointer-enter', nowMs: 300 });
    state = stepIsland(state, { type: 'tick', nowMs: 800 });
    expect(deriveVisualState(state)).toBe('idle');

    state = stepIsland(state, { type: 'pointer-leave', nowMs: 900 });
    state = stepIsland(state, { type: 'pointer-enter', nowMs: 1000 });
    state = stepIsland(state, { type: 'tick', nowMs: 1250 });
    expect(deriveVisualState(state)).toBe('expanded');
  });

  it('handles click, hotkey, text input focus hold, thin mode, fullscreen, and monitor switches', () => {
    let state = createIslandMachineState('m1');
    state = stepIsland(state, { type: 'presence', presence: 'thin' });
    expect(deriveVisualState(state)).toBe('thin');

    state = stepIsland(state, { type: 'click-pill' });
    expect(deriveVisualState(state)).toBe('expanded');

    // Monitor switch while expanded preserves expanded state without flicker.
    state = stepIsland(state, { type: 'monitor-switch', monitorId: 'm2' });
    expect(state.monitorId).toBe('m2');
    expect(deriveVisualState(state)).toBe('expanded');

    // Focusing input suppresses hover-out collapse.
    state = stepIsland(state, { type: 'focus-input' });
    state = stepIsland(state, { type: 'pointer-leave', nowMs: 100 });
    state = stepIsland(state, { type: 'tick', nowMs: 5000 });
    expect(deriveVisualState(state)).toBe('expanded');

    // Hotkey collapses focused island; second hotkey re-opens focused.
    state = stepIsland(state, { type: 'toggle-hotkey' });
    expect(deriveVisualState(state)).toBe('thin');
    state = stepIsland(state, { type: 'toggle-hotkey' });
    expect(deriveVisualState(state)).toBe('expanded');
    expect(state.inputFocused).toBe(true);

    // Fullscreen hides and clears focus.
    state = stepIsland(state, { type: 'presence', presence: 'hidden' });
    expect(deriveVisualState(state)).toBe('hidden');
    expect(state.inputFocused).toBe(false);
    expect(transitionMode(true)).toBe('instant');
    expect(transitionMode(false)).toBe('spring');
  });

  it('switches tabs via arrows, clamped wheel, and touchpad swipe accumulators', () => {
    expect(moveTabIndex(0, -1, 5, true)).toBe(4);
    expect(moveTabIndex(4, 1, 5, true)).toBe(0);
    expect(moveTabIndex(0, -1, 5, false)).toBe(0);
    expect(moveTabIndex(4, 1, 5, false)).toBe(4);

    let acc = 0;
    const r1 = accumulateWheelStep(acc, 40);
    expect(r1.step).toBe(0);
    acc = r1.remainder;
    const r2 = accumulateWheelStep(acc, 50);
    expect(r2.step).toBe(1);
    // Reversing direction resets accumulator cleanly.
    const r3 = accumulateWheelStep(60, -30);
    expect(r3).toEqual({ step: 0, remainder: -30 });
  });

  it('derives note titles and groups workbench and agenda items', () => {
    expect(noteTitleFromBody('\n  First heading line  \nsecond')).toBe('First heading line');
    expect(noteTitleFromBody('   \n  ')).toBe('Untitled note');
    expect(noteTitleFromBody('a'.repeat(60)).length).toBe(48);

    const grouped = groupWorkbenchPlanets([
      { id: 'git:1', providerId: 'git', orbit: 'projects', title: 'orbit-os', subtitle: 'main', badge: '2', weight: 0.9, startsAt: null, endsAt: null },
      { id: 'claude:1', providerId: 'claude', orbit: 'now', title: 'UI-3 planning', subtitle: 'orbit-os', badge: null, weight: 0.8, startsAt: null, endsAt: null },
      { id: 'folders:1', providerId: 'folders', orbit: 'tools', title: 'Projects', subtitle: null, badge: null, weight: 0.5, startsAt: null, endsAt: null },
      { id: 'skills:1', providerId: 'skills', orbit: 'skills', title: 'tdd', subtitle: 'testing', badge: null, weight: 0.4, startsAt: null, endsAt: null },
    ]);
    expect(grouped.repos.map((r) => r.id)).toEqual(['git:1']);
    expect(grouped.sessions.map((s) => s.id)).toEqual(['claude:1']);
    expect(grouped.folders.map((f) => f.id)).toEqual(['folders:1']);
    expect(grouped.skills.map((k) => k.id)).toEqual(['skills:1']);

    const agenda = selectAgendaEvents([
      { id: 'cal:2', providerId: 'calendar', orbit: 'day', title: 'Later', subtitle: null, badge: null, weight: 0.5, startsAt: 2000, endsAt: 3000 },
      { id: 'cal:1', providerId: 'calendar', orbit: 'day', title: 'Earlier', subtitle: null, badge: null, weight: 0.5, startsAt: 1000, endsAt: 1500 },
    ]);
    expect(agenda.map((e) => e.id)).toEqual(['cal:1', 'cal:2']);
  });
});
