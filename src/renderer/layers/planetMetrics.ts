// Planet drawing numbers that other layers need to stay clear of planets. Pure constants, no Pixi.

/** A hovered planet is drawn this much larger than its layout size. */
export const PLANET_HOVER_SCALE = 1.08;

/**
 * Radius, as a share of the layout size, that a planet's drawing can reach: the hovered body (0.5 * 1.08),
 * the focus ring (0.5 * 1.3) and the corner moon badge (centre 0.36 * sqrt(2) out, plus its own radius).
 * Text that must not be covered keeps out of this circle.
 */
export const PLANET_REACH_SHARE = 0.68;
