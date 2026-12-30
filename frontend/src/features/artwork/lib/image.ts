import { send, type Target } from "@/shared/bridge";

function fromDataUrl(source: string) {
  const [header, data] = source.split(",");
  return new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))], {
    type: header.slice(5, header.indexOf(";")),
  });
}

export async function encodeImage(
  source: File | string,
  target: Target | null,
  surface: "center" | "tv",
) {
  const bitmap = await createImageBitmap(
    typeof source === "string" ? fromDataUrl(source) : source,
  );
  const canvas = document.createElement("canvas");
  try {
    const maxSize = target ? (surface === "center" ? 768 : 900) : 4096;
    const scale = Math.min(1, maxSize / Math.max(bitmap.width, bitmap.height));
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    const context = canvas.getContext("2d");
    if (!context) throw new Error("Canvas unavailable");
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  } finally {
    bitmap.close();
  }
  const image = canvas.toDataURL(
    "image/jpeg",
    surface === "center" ? 0.94 : 0.92,
  );
  const limit = target ? 2_000_000 : 32_000_000;
  return surface === "tv" && image.length > limit
    ? canvas.toDataURL("image/jpeg", 0.78)
    : image;
}

export function saveArtwork(target: Target | null, image: string) {
  if (target) send("cover", { ...target, image });
  else send("wallpaper", { image });
}
