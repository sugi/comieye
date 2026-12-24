onmessage = async (e: MessageEvent<[number, Uint8Array<ArrayBuffer>]>) => {
  const [id, image] = e.data;
  const bitmap = await createImageBitmap(new Blob([image])).catch(() => null);
  (postMessage as (m: unknown, t: Transferable[]) => void)([id, bitmap], bitmap ? [bitmap] : []);
};
