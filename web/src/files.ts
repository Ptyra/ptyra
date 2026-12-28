import type { ChatFile } from "./source.ts";

export type DraftFile = ChatFile & { data: string };

function bytesToBase64(bytes: Uint8Array) {
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

export async function readDraft(file: File): Promise<DraftFile> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  if (!bytes.length || bytes.length > 8 * 1024 * 1024) throw new Error("File is empty or larger than 8 MiB.");
  const mime = file.type || "application/octet-stream";
  const data = bytesToBase64(bytes);
  return {
    name: file.name || (mime.startsWith("image/") ? "image.png" : "file"),
    mime,
    data,
    preview: mime.startsWith("image/") ? `data:${mime};base64,${data}` : undefined,
  };
}

export function quotePath(path: string) {
  return `'${path.replace(/'/g, `'\\''`)}'`;
}
