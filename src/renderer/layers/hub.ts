// Hub: the lit orb from v1 (CentralOrb) in the middle, or a dashed empty ring when there are no planets yet.
import { Container, Sprite } from 'pixi.js';
import type { Scene } from '../../engine';
import type { HubTextures, ShapeTextures } from '../atlas';
import { isLightPalette } from '../palette';
import type { RenderPalette } from '../palette';

const EMPTY_ALPHA = 0.7;

export class HubLayer {
  readonly container = new Container();
  private readonly glow: Sprite;
  private readonly body: Sprite;
  private readonly empty: Sprite;
  private readonly centered: readonly Sprite[];

  constructor(shapes: ShapeTextures, hub: HubTextures) {
    this.glow = this.sprite(shapes.glow);
    this.body = this.sprite(hub.body);
    this.empty = this.sprite(hub.empty);
    this.centered = [this.glow, this.body, this.empty];
  }

  /** New body and empty-ring textures after a palette change. The caller destroys the old ones. */
  setTextures(hub: HubTextures): void {
    this.body.texture = hub.body;
    this.empty.texture = hub.empty;
  }

  draw(scene: Scene, palette: RenderPalette, isEmpty: boolean): void {
    const { x, y, radius } = scene.hub;
    const diameter = radius * 2;
    for (const sprite of this.centered) sprite.position.set(x, y);
    this.glow.visible = !isEmpty && !isLightPalette(palette);
    this.glow.width = diameter * 2.4;
    this.glow.height = diameter * 2.4;
    this.glow.tint = palette.hubGlow.color;
    this.glow.alpha = 0.2;
    this.body.visible = !isEmpty;
    this.body.width = diameter;
    this.body.height = diameter;
    this.empty.visible = isEmpty;
    this.empty.width = diameter;
    this.empty.height = diameter;
    this.empty.tint = palette.emptyRing.color;
    this.empty.alpha = EMPTY_ALPHA;
  }

  destroy(): void {
    this.container.destroy({ children: true });
  }

  private sprite(texture: Sprite['texture']): Sprite {
    const sprite = new Sprite(texture);
    sprite.anchor.set(0.5);
    this.container.addChild(sprite);
    return sprite;
  }
}
