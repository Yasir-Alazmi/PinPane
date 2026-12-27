/** Turns a drawing or a photo of a signature into a small see-through picture. */

export interface Picture {
  /** A PNG as a `data:` address. */
  url: string;
  /** Width over height. */
  ratio: number;
}

const LONGEST = 1000;
const STORE = 'pinpane-signature';

/** Paper is the lightest part of the photo; ink is what is clearly darker than it. */
function clearPaper(pixels: Uint8ClampedArray) {
  const light = (i: number) => 0.3 * pixels[i] + 0.59 * pixels[i + 1] + 0.11 * pixels[i + 2];
  const counts = new Array<number>(256).fill(0);
  let seen = 0;
  for (let i = 0; i < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue;
    counts[Math.round(light(i))]++;
    seen++;
  }
  // The middle one of all lights: most of such a photo is paper.
  let paper = 0;
  for (let sum = 0; paper < 255 && sum + counts[paper] < seen / 2; paper++) sum += counts[paper];
  const [from, to] = [paper * 0.85, paper * 0.6];
  for (let i = 0; i < pixels.length; i += 4) {
    const ink = Math.max(0, Math.min(1, (from - light(i)) / Math.max(1, from - to)));
    pixels[i + 3] = Math.round(pixels[i + 3] * ink);
  }
}

/** The canvas without its empty edges. Null when nothing is on it. */
export function trimmed(canvas: HTMLCanvasElement): Picture | null {
  const { width, height } = canvas;
  const pixels = canvas.getContext('2d')?.getImageData(0, 0, width, height).data;
  if (!pixels) return null;
  let [left, top, right, bottom] = [width, height, -1, -1];
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if (pixels[(y * width + x) * 4 + 3] < 24) continue;
      left = Math.min(left, x);
      right = Math.max(right, x);
      top = Math.min(top, y);
      bottom = y;
    }
  }
  if (right < left) return null;
  const cut = document.createElement('canvas');
  cut.width = right - left + 1;
  cut.height = bottom - top + 1;
  cut.getContext('2d')?.drawImage(canvas, -left, -top);
  return { url: cut.toDataURL('image/png'), ratio: cut.width / cut.height };
}

/** Rejects a file that is not a picture. */
export async function fromFile(file: File, withoutPaper: boolean): Promise<Picture | null> {
  const image = await createImageBitmap(file);
  const by = Math.min(1, LONGEST / Math.max(image.width, image.height));
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(image.width * by));
  canvas.height = Math.max(1, Math.round(image.height * by));
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;
  ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
  image.close();
  if (withoutPaper) {
    const all = ctx.getImageData(0, 0, canvas.width, canvas.height);
    clearPaper(all.data);
    ctx.putImageData(all, 0, 0);
  }
  return trimmed(canvas);
}

/** The signature kept on this computer, if the user asked for that. */
export function kept(): Picture | null {
  try {
    const picture = JSON.parse(localStorage.getItem(STORE) ?? 'null') as Picture | null;
    return picture?.url.startsWith('data:image/png;base64,') && picture.ratio > 0 ? picture : null;
  } catch {
    return null;
  }
}

export function keep(picture: Picture | null) {
  try {
    if (picture) localStorage.setItem(STORE, JSON.stringify(picture));
    else localStorage.removeItem(STORE);
  } catch {
    // Without storage it is only not remembered.
  }
}
