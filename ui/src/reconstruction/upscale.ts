// Catmull-Rom at 1/4 pixel plus a small second-difference sharpening
// term. Limit overshoot on high-contrast edges such as white court lines.
function quarter(a: number, b: number, c: number, d: number) {
  const cubic = (-9 * a + 111 * b + 29 * c - 3 * d) / 128;
  const detail = (3 * (2 * b - a - c) + (2 * c - b - d)) / 24;
  return Math.max(Math.min(b, c) - 5, Math.min(Math.max(b, c) + 5, cubic + detail));
}

// One texel of the picture at twice its size. This keeps the player
// fitter from retaining up to 160 enlarged crops during a match scan.
export function textureSampler(source: ImageData) {
  const { width, height, data } = source;
  const row = new Uint8ClampedArray(12);
  const rgb = new Uint8ClampedArray(3);
  return (x: number, y: number) => {
    const u = Math.max(0, Math.min(width * 2 - 1, Math.floor(x * 2)));
    const v = Math.max(0, Math.min(height * 2 - 1, Math.floor(y * 2)));
    const dx = u % 2 ? 1 : -1, dy = v % 2 ? 1 : -1;
    const column = (offset: number) => 4 * Math.max(0, Math.min(width - 1, (u >> 1) + offset * dx));
    const a = column(-1), b = column(0), c = column(1), d = column(2);
    for (let i = 0; i < 4; i++) {
      const start = 4 * width * Math.max(0, Math.min(height - 1, (v >> 1) + (i - 1) * dy));
      for (let k = 0; k < 3; k++) {
        const j = start + k;
        row[i * 3 + k] = quarter(data[j + a], data[j + b], data[j + c], data[j + d]);
      }
    }
    for (let k = 0; k < 3; k++) rgb[k] = quarter(row[k], row[k + 3], row[k + 6], row[k + 9]);
    return rgb;
  };
}
