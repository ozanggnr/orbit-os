// Orbit rings with chronograph ticks, small-caps orbit labels, Day ring mono hour ticks/labels,
// amber duration arcs with rounded caps, and luminous amber "now" marker. Redrawn only on change.
import { Container, Graphics, Text, TextStyle } from 'pixi.js';
import type { Scene } from '../../engine';
import { isLightPalette, orbitNameColor, orbitTint } from '../palette';
import {
  DAY_HOURS,
  HOUR_LABEL_OFFSET_PX,
  RING_NAME_FONT_PX,
  RING_NAME_LIFT_PX,
} from './ringNameLayout';
import type { RenderPalette } from '../palette';
import { RingNameTracker } from './ringNameTracker';

const RING_WIDTH_PX = 1;
const ARC_WIDTH_PX = 3.5;
const ARC_ALPHA = 0.55;
const TICK_COUNT = 24;
const TICK_LEN_PX = 3;
const MAJOR_TICK_LEN_PX = 6;
const NOW_TICK_HALF_PX = 8;
const NOW_DOT_RADIUS_PX = 4;
const LABEL_FONT_PX = RING_NAME_FONT_PX;
const LABEL_LIFT_PX = RING_NAME_LIFT_PX;
const NAME_ALPHA = 1;

function domainColorFor(orbitId: string, palette: RenderPalette): number {
  const tint = orbitTint(palette, orbitId);
  if (tint !== undefined) return tint.color;
  if (orbitId === 'day') return palette.domainTime.color;
  if (orbitId === 'favorites' || orbitId === 'tools') return palette.domainTool.color;
  return palette.domainEng.color;
}

export class RingLayer {
  readonly container = new Container();
  private readonly graphics = new Graphics();
  private readonly markerLayer = new Container();
  private readonly labelLayer = new Container();
  private readonly orbitLabels = new Map<string, Text>();
  private readonly hourLabels = new Map<number, Text>();
  private readonly markerViews: Graphics[] = [];
  private readonly markerRadii: number[] = [];
  private readonly nameTracker = new RingNameTracker();
  private namesEasing = false;
  /** Orbit names with no free spot: drawn only while one of that orbit's planets is hovered or focused. */
  private readonly hiddenNames = new Set<string>();
  private readonly radii: number[] = [];
  private readonly arcStamps: number[] = [];
  private centerX = Number.NaN;
  private centerY = Number.NaN;
  private paletteStamp: RenderPalette | null = null;
  private markerPaletteStamp: RenderPalette | null = null;

  constructor() {
    this.container.addChild(this.graphics, this.markerLayer, this.labelLayer);
  }

  /** True while a ring name is still easing to a new spot: the caller must draw another frame. */
  get isEasing(): boolean {
    return this.namesEasing;
  }

  draw(scene: Scene, palette: RenderPalette, nowMs: number, reducedMotion: boolean): void {
    this.updateMarkers(scene, palette);
    if (!this.changed(scene, palette)) {
      this.moveLabelsClearOfPlanets(scene, nowMs, reducedMotion);
      this.revealHiddenNames(scene);
      return;
    }
    this.paletteStamp = palette;
    this.centerX = scene.hub.x;
    this.centerY = scene.hub.y;
    this.radii.length = scene.orbits.length;
    this.arcStamps.length = scene.clockArcs.length;

    this.graphics.clear();
    const seenOrbits = new Set<string>();
    let dayRadius = 0;

    scene.orbits.forEach((orbit, index) => {
      this.radii[index] = orbit.radius;
      if (orbit.radius <= 0) return;
      seenOrbits.add(orbit.id);
      const isClock = orbit.positioning === 'clock';
      this.drawOrbitRing(orbit.id, orbit.radius, isClock, palette);
      if (isClock) dayRadius = orbit.radius;
    });

    for (const [id, text] of this.orbitLabels) {
      text.visible = seenOrbits.has(id);
    }
    this.placeHourLabels(dayRadius, palette);
    this.drawArcs(scene, palette);
    this.moveLabelsClearOfPlanets(scene, nowMs, reducedMotion);
    this.revealHiddenNames(scene);
  }

  private drawOrbitRing(orbitId: string, radius: number, isClock: boolean, palette: RenderPalette): void {
    const accentColor = domainColorFor(orbitId, palette);
    this.graphics.circle(this.centerX, this.centerY, radius);
    this.graphics.stroke({ width: RING_WIDTH_PX, color: palette.ring.color, alpha: palette.ring.alpha });
    this.graphics.circle(this.centerX, this.centerY, radius);
    this.graphics.stroke({ width: RING_WIDTH_PX, color: accentColor, alpha: isLightPalette(palette) ? 0.16 : 0.14 });

    let hasMajor = false;
    for (let t = 0; t < TICK_COUNT; t += 1) {
      if (isClock && t % 3 === 0) {
        hasMajor = true;
        continue;
      }
      const angle = -Math.PI / 2 + (t / TICK_COUNT) * Math.PI * 2;
      const cos = Math.cos(angle);
      const sin = Math.sin(angle);
      this.graphics.moveTo(this.centerX + (radius - TICK_LEN_PX / 2) * cos, this.centerY + (radius - TICK_LEN_PX / 2) * sin);
      this.graphics.lineTo(this.centerX + (radius + TICK_LEN_PX / 2) * cos, this.centerY + (radius + TICK_LEN_PX / 2) * sin);
    }
    this.graphics.stroke({ width: 1, color: palette.ring.color, alpha: 0.3 });

    if (hasMajor) {
      for (let t = 0; t < TICK_COUNT; t += 3) {
        const angle = -Math.PI / 2 + (t / TICK_COUNT) * Math.PI * 2;
        const cos = Math.cos(angle);
        const sin = Math.sin(angle);
        this.graphics.moveTo(this.centerX + (radius - MAJOR_TICK_LEN_PX / 2) * cos, this.centerY + (radius - MAJOR_TICK_LEN_PX / 2) * sin);
        this.graphics.lineTo(this.centerX + (radius + MAJOR_TICK_LEN_PX / 2) * cos, this.centerY + (radius + MAJOR_TICK_LEN_PX / 2) * sin);
      }
      this.graphics.stroke({ width: 1.5, color: accentColor, alpha: 0.55 });
    }
    this.placeOrbitLabel(orbitId, radius, palette);
  }

  destroy(): void {
    this.orbitLabels.clear();
    this.hourLabels.clear();
    this.markerViews.length = 0;
    this.markerRadii.length = 0;
    this.container.destroy({ children: true });
  }

  private drawArcs(scene: Scene, palette: RenderPalette): void {
    const amber = palette.domainTime.color;
    scene.clockArcs.forEach((arc, index) => {
      this.arcStamps[index] = arc.startAngle + arc.endAngle * 13 + arc.presence * 7;
      if (arc.radius <= 0 || arc.presence <= 0) return;
      this.graphics.moveTo(
        this.centerX + arc.radius * Math.cos(arc.startAngle),
        this.centerY + arc.radius * Math.sin(arc.startAngle),
      );
      this.graphics.arc(this.centerX, this.centerY, arc.radius, arc.startAngle, arc.endAngle);
      this.graphics.stroke({
        width: ARC_WIDTH_PX,
        color: amber,
        alpha: ARC_ALPHA * arc.presence,
        cap: 'round',
      });
    });
  }

  /** Rotates pooled "now" markers without clearing or rebuilding the static orbit rings. */
  private updateMarkers(scene: Scene, palette: RenderPalette): void {
    const paletteChanged = palette !== this.markerPaletteStamp;
    this.markerPaletteStamp = palette;
    const amber = palette.domainTime.color;
    const count = scene.clockMarkers.length;
    for (let i = 0; i < count; i += 1) {
      const marker = scene.clockMarkers[i]!;
      let view = this.markerViews[i];
      if (view === undefined) {
        view = new Graphics();
        this.markerViews[i] = view;
        this.markerRadii[i] = Number.NaN;
        this.markerLayer.addChild(view);
      }
      view.visible = marker.radius > 0;
      if (marker.radius <= 0) continue;
      if (paletteChanged || this.markerRadii[i] !== marker.radius) {
        this.markerRadii[i] = marker.radius;
        const inner = Math.max(0, marker.radius - NOW_TICK_HALF_PX);
        const outer = marker.radius + NOW_TICK_HALF_PX;
        view.clear();
        view.moveTo(inner, 0);
        view.lineTo(outer, 0);
        view.stroke({ width: 2, color: amber, alpha: 0.95, cap: 'round' });
        view.circle(marker.radius, 0, NOW_DOT_RADIUS_PX);
        view.fill({ color: amber, alpha: 1 });
      }
      view.position.set(scene.hub.x, scene.hub.y);
      view.rotation = marker.angle;
    }
    for (let i = count; i < this.markerViews.length; i += 1) {
      this.markerViews[i]!.visible = false;
    }
  }

  private placeOrbitLabel(orbitId: string, radius: number, palette: RenderPalette): void {
    let label = this.orbitLabels.get(orbitId);
    if (label === undefined) {
      label = new Text({
        text: orbitId.toUpperCase(),
        style: new TextStyle({
          fontFamily: '"Inter Variable", system-ui, sans-serif',
          fontSize: LABEL_FONT_PX,
          fontWeight: '600',
          letterSpacing: 1.4,
          fill: orbitNameColor(palette, orbitId).color,
        }),
      });
      label.anchor.set(0.5, 1);
      this.orbitLabels.set(orbitId, label);
      this.labelLayer.addChild(label);
    } else {
      label.style.fill = orbitNameColor(palette, orbitId).color;
    }
    label.visible = true;
    label.alpha = NAME_ALPHA;
    label.position.set(this.centerX, this.centerY - radius - LABEL_LIFT_PX);
  }

  /**
   * Places each orbit name from this frame's scene: the nearest spot along its ring that no planet, the hub, another
   * label or the command bar covers (ringNameLayout.ts). A change of spot eases over about 140 ms with the real
   * elapsed time, and under reduced motion it does not ease at all (ringNameMotion.ts). Moves text only, no redraw.
   */
  private moveLabelsClearOfPlanets(scene: Scene, nowMs: number, reducedMotion: boolean): void {
    const frame = this.nameTracker.update(scene, (id) => this.orbitLabels.get(id)?.width ?? 0, nowMs, reducedMotion);
    this.namesEasing = frame.easing;
    this.hiddenNames.clear();
    for (const name of frame.names) {
      const label = this.orbitLabels.get(name.id);
      if (label === undefined || !label.visible) continue;
      label.position.set(name.x, name.y);
      if (name.hidden) this.hiddenNames.add(name.id);
      else label.alpha = NAME_ALPHA;
    }
  }

  /** Hidden names stay invisible except while a planet of their orbit is hovered or focused. */
  private revealHiddenNames(scene: Scene): void {
    if (this.hiddenNames.size === 0) return;
    for (const id of this.hiddenNames) {
      const label = this.orbitLabels.get(id);
      if (label !== undefined) label.alpha = 0;
    }
    for (const planet of scene.planets) {
      if (planet.state !== 'hover' && planet.state !== 'focus') continue;
      if (!this.hiddenNames.has(planet.orbitId)) continue;
      const label = this.orbitLabels.get(planet.orbitId);
      if (label !== undefined) label.alpha = NAME_ALPHA;
    }
  }

  private placeHourLabels(dayRadius: number, palette: RenderPalette): void {
    for (const hour of DAY_HOURS) {
      let label = this.hourLabels.get(hour);
      if (dayRadius <= 0) {
        if (label !== undefined) label.visible = false;
        continue;
      }
      if (label === undefined) {
        label = new Text({
          text: String(hour).padStart(2, '0'),
          style: new TextStyle({
            fontFamily: '"JetBrains Mono Variable", ui-monospace, monospace',
            fontSize: LABEL_FONT_PX,
            fontWeight: '500',
            fill: palette.domainTimeText.color,
          }),
        });
        label.anchor.set(0.5);
        this.hourLabels.set(hour, label);
        this.labelLayer.addChild(label);
      } else {
        label.style.fill = palette.domainTimeText.color;
      }
      const angle = -Math.PI / 2 + (hour / 24) * Math.PI * 2;
      const r = dayRadius + HOUR_LABEL_OFFSET_PX;
      label.visible = true;
      label.alpha = 1;
      label.position.set(this.centerX + r * Math.cos(angle), this.centerY + r * Math.sin(angle));
    }
  }

  private changed(scene: Scene, palette: RenderPalette): boolean {
    if (palette !== this.paletteStamp) return true;
    if (scene.hub.x !== this.centerX || scene.hub.y !== this.centerY) return true;
    if (scene.orbits.length !== this.radii.length) return true;
    if (scene.clockArcs.length !== this.arcStamps.length) return true;
    for (let index = 0; index < scene.orbits.length; index += 1) {
      if (scene.orbits[index]?.radius !== this.radii[index]) return true;
    }
    for (let index = 0; index < scene.clockArcs.length; index += 1) {
      const arc = scene.clockArcs[index]!;
      if (arc.startAngle + arc.endAngle * 13 + arc.presence * 7 !== this.arcStamps[index]) return true;
    }
    return false;
  }
}
