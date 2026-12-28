import { api } from "./api";
import { isAndroid } from "./platform";
import type { LogoVariant } from "./logo";
import coralIcon from "./assets/logos/coral.png";
import inkIcon from "./assets/logos/ink.png";
import whiteIcon from "./assets/logos/white.png";
import blueIcon from "./assets/logos/blue.png";
import spaceIcon from "./assets/logos/space.png";
import amethystIcon from "./assets/logos/amethyst.png";

// The six logo variants are pre-rendered with the real ANS font (see make_logo_icons.py) and
// bundled with the web view. On demand they are drawn into a canvas: the RGBA pixels update the
// native window icon (taskbar / Alt+Tab) and the PNG updates the Windows toast / Action Center icon.

const ICON_URLS: Record<LogoVariant, string> = {
  coral: coralIcon,
  ink: inkIcon,
  white: whiteIcon,
  blue: blueIcon,
  space: spaceIcon,
  amethyst: amethystIcon,
};
const ICON_SIZE = 256;
const applied = new Map<LogoVariant, Promise<void>>();

function toBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunk = 0x8000;
  for (let offset = 0; offset < bytes.length; offset += chunk) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunk));
  }
  return btoa(binary);
}

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error("не удалось загрузить значок логотипа"));
    img.src = src;
  });
}

async function rasterize(variant: LogoVariant) {
  const img = await loadImage(ICON_URLS[variant]);
  const canvas = document.createElement("canvas");
  canvas.width = ICON_SIZE;
  canvas.height = ICON_SIZE;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("canvas 2d недоступен");
  ctx.clearRect(0, 0, ICON_SIZE, ICON_SIZE);
  ctx.drawImage(img, 0, 0, ICON_SIZE, ICON_SIZE);
  const pixels = ctx.getImageData(0, 0, ICON_SIZE, ICON_SIZE).data;
  const png = canvas.toDataURL("image/png");
  return {
    rgbaBase64: toBase64(new Uint8Array(pixels.buffer, pixels.byteOffset, pixels.byteLength)),
    pngBase64: png.slice(png.indexOf(",") + 1),
    width: ICON_SIZE,
    height: ICON_SIZE,
  };
}

/** Applies the selected logo to the native window icon and the Windows notification icon. */
export function applyAppLogo(variant: LogoVariant): Promise<void> {
  if (isAndroid) return Promise.resolve();
  const cached = applied.get(variant);
  if (cached) return cached;
  const task = rasterize(variant)
    .then((payload) => api.setAppLogo(payload))
    .catch(() => {
      /* preview without Tauri or a transient failure: retry the next time the logo changes */
    })
    .finally(() => {
      // Deduplicate only simultaneous calls: switching coral → blue → coral must send coral again,
      // otherwise the native window/toast icon would stay blue while the UI shows coral again.
      applied.delete(variant);
    });
  applied.set(variant, task);
  return task;
}
