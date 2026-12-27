// Minimal PNG reader and pixel comparison for the measurement scripts. Reads 8-bit RGB and RGBA PNGs that are not
// interlaced, which is what Playwright and the browser produce. No dependency.
import { Buffer } from 'node:buffer';
import { inflateSync } from 'node:zlib';

export function decodePng(buffer) {
  let position = 8;
  let width = 0;
  let height = 0;
  let colorType = 6;
  const parts = [];
  while (position < buffer.length) {
    const length = buffer.readUInt32BE(position);
    const type = buffer.toString('ascii', position + 4, position + 8);
    const data = buffer.subarray(position + 8, position + 8 + length);
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      colorType = data[9];
      if (data[8] !== 8 || data[12] !== 0) throw new Error('only 8-bit, non-interlaced PNG is supported');
    }
    if (type === 'IDAT') parts.push(data);
    position += 12 + length;
  }
  const bytes = colorType === 6 ? 4 : 3;
  const raw = inflateSync(Buffer.concat(parts));
  const stride = width * bytes;
  const out = Buffer.alloc(height * stride);
  for (let y = 0; y < height; y += 1) {
    const filter = raw[y * (stride + 1)];
    for (let x = 0; x < stride; x += 1) {
      const value = raw[y * (stride + 1) + 1 + x];
      const left = x >= bytes ? out[y * stride + x - bytes] : 0;
      const up = y > 0 ? out[(y - 1) * stride + x] : 0;
      const upLeft = x >= bytes && y > 0 ? out[(y - 1) * stride + x - bytes] : 0;
      let result = value;
      if (filter === 1) result = value + left;
      else if (filter === 2) result = value + up;
      else if (filter === 3) result = value + ((left + up) >> 1);
      else if (filter === 4) {
        const estimate = left + up - upLeft;
        const distanceLeft = Math.abs(estimate - left);
        const distanceUp = Math.abs(estimate - up);
        const distanceUpLeft = Math.abs(estimate - upLeft);
        result = value + (distanceLeft <= distanceUp && distanceLeft <= distanceUpLeft ? left : distanceUp <= distanceUpLeft ? up : upLeft);
      }
      out[y * stride + x] = result & 255;
    }
  }
  return { width, height, bytes, data: out };
}

/**
 * Compares two images of the same size. `changed` counts pixels where any channel differs by more than `tolerance`.
 * `masks` are rectangles {x, y, width, height} (for example the clock) that are left out of the count.
 */
export function compareImages(a, b, { tolerance = 24, masks = [] } = {}) {
  if (a.width !== b.width || a.height !== b.height) return { comparable: false, changed: 0, total: 0, fraction: 1 };
  let changed = 0;
  let total = 0;
  for (let y = 0; y < a.height; y += 1) {
    for (let x = 0; x < a.width; x += 1) {
      if (masks.some((m) => x >= m.x && x < m.x + m.width && y >= m.y && y < m.y + m.height)) continue;
      total += 1;
      const ia = (y * a.width + x) * a.bytes;
      const ib = (y * b.width + x) * b.bytes;
      for (let c = 0; c < 3; c += 1) {
        if (Math.abs((a.data[ia + c] ?? 0) - (b.data[ib + c] ?? 0)) > tolerance) {
          changed += 1;
          break;
        }
      }
    }
  }
  return { comparable: true, changed, total, fraction: total === 0 ? 0 : changed / total };
}

/** Share of pixels that differ from the most common colour: near zero means the image is blank. */
export function contentFraction(image) {
  const counts = new Map();
  const step = 4;
  let sampled = 0;
  for (let y = 0; y < image.height; y += step) {
    for (let x = 0; x < image.width; x += step) {
      const i = (y * image.width + x) * image.bytes;
      const key = `${image.data[i] >> 3},${image.data[i + 1] >> 3},${image.data[i + 2] >> 3}`;
      counts.set(key, (counts.get(key) ?? 0) + 1);
      sampled += 1;
    }
  }
  const most = Math.max(...counts.values());
  return sampled === 0 ? 0 : 1 - most / sampled;
}
