import type { Body } from "../bindings/Body";

interface Crop {
  rect: [number, number, number, number];
  offset: number;
  face: [number, number, number][];
}

export type PlayerPicture = ReturnType<ReturnType<typeof playerScan>["picture"]>;

// The pose and crop must come from the same decoded picture, including
// for variable-frame-rate recordings. See bodies/views.rs.
export function playerScan(packet: ArrayBuffer) {
  const bytes = new DataView(packet).getUint32(0, true);
  const header = new TextDecoder().decode(new Uint8Array(packet, 4, bytes));
  const { body, size, crops, portrait }: {
    body: Body; size: [number, number]; crops: Crop[]; portrait?: { offset: number; size: number };
  } = JSON.parse(header);
  if (body.frames.length !== crops.length) throw new Error("Missing player pictures.");
  const rgb = new Uint8Array(packet, 4 + bytes);
  function picture(index: number) {
    const { rect: [x, y, width, height], offset, face } = crops[index];
    if (width < 1 || height < 1 || x < 0 || y < 0 || x + width > size[0] || y + height > size[1]
        || offset < 0 || offset + width * height * 3 > rgb.length) throw new Error("Invalid player picture.");
    const original = new ImageData(width, height);
    const { data } = original;
    for (let j = 0, i = offset; j < data.length; j += 4) {
      data[j] = rgb[i++];
      data[j + 1] = rgb[i++];
      data[j + 2] = rgb[i++];
      data[j + 3] = 255;
    }
    return { original, x, y, w: size[0], h: size[1], face };
  }
  // A face restored from the clearest frontal views, when the model is there.
  let restored: ImageData | undefined;
  if (portrait && portrait.offset >= 0 && portrait.offset + portrait.size ** 2 * 3 <= rgb.length) {
    restored = new ImageData(portrait.size, portrait.size);
    const { data } = restored;
    for (let j = 0, i = portrait.offset; j < data.length; j += 4) {
      data[j] = rgb[i++];
      data[j + 1] = rgb[i++];
      data[j + 2] = rgb[i++];
      data[j + 3] = 255;
    }
  }
  return { body, picture, restored };
}
