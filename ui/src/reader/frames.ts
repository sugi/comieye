import { t } from "../i18n.ts";
import type { Header } from "../api.ts";

export interface Frame { header: Header; image: Uint8Array<ArrayBuffer> }

/** Told about each part of a page after its first one: its size, the time spent waiting for it, and the bytes still missing. */
export type Meter = (bytes: number, ms: number, left: number) => void;

/** Splits the page stream into frames. The next frame is not read before it is asked for. */
export class FrameReader {
  #rest: Uint8Array = new Uint8Array(0);
  #source: ReadableStreamDefaultReader<Uint8Array>;
  #meter: Meter | undefined;

  constructor(stream: ReadableStream<Uint8Array>, meter?: Meter) {
    this.#source = stream.getReader();
    this.#meter = meter;
  }

  /** `null` at the end of the stream. */
  async next(): Promise<Frame | null> {
    const head = await this.#part();
    if (!head) return null;
    const image = await this.#part();
    if (!image) throw new Error(t("the page stream ended early"));
    return { header: JSON.parse(new TextDecoder().decode(head)) as Header, image };
  }

  async #part() {
    const n = await this.#take(4);
    return n && this.#take(new DataView(n.buffer).getUint32(0, true));
  }

  async #take(size: number): Promise<Uint8Array<ArrayBuffer> | null> {
    const out = new Uint8Array(size);
    for (let have = 0; have < size;) {
      if (!this.#rest.length) {
        const from = this.#meter && have ? performance.now() : 0;
        const { value, done } = await this.#source.read();
        if (done) {
          if (have) throw new Error(t("the page stream ended early"));
          return null;
        }
        this.#rest = value;
        if (from) this.#meter!(value.length, performance.now() - from, Math.max(size - have - value.length, 0));
      }
      const n = Math.min(this.#rest.length, size - have);
      out.set(this.#rest.subarray(0, n), have);
      this.#rest = this.#rest.subarray(n);
      have += n;
    }
    return out;
  }
}
