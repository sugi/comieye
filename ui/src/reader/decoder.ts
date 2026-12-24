/** Decodes images in web workers. Chromium decodes `<img>` elements one at a time, which is too slow. */
export class Decoder {
  #workers: { worker: Worker; busy: number }[];
  /** Workers can finish out of order, so every job has an id. */
  #jobs = new Map<number, (b: ImageBitmap | null) => void>();
  #next = 0;

  constructor(count = 2) {
    this.#workers = Array.from({ length: count }, () => {
      const w = { worker: new Worker("reader/decode-worker.js"), busy: 0 };
      w.worker.onmessage = (e: MessageEvent<[number, ImageBitmap | null]>) => {
        w.busy--;
        this.#jobs.get(e.data[0])!(e.data[1]);
        this.#jobs.delete(e.data[0]);
      };
      return w;
    });
  }

  decode(image: Uint8Array): Promise<ImageBitmap | null> {
    const w = this.#workers.reduce((a, b) => (b.busy < a.busy ? b : a)), id = this.#next++;
    w.busy++;
    return new Promise((ok) => {
      this.#jobs.set(id, ok);
      w.worker.postMessage([id, image]);
    });
  }

  close() {
    for (const w of this.#workers) w.worker.terminate();
  }
}
