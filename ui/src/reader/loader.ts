import { t } from "../i18n.ts";
import type { Header } from "../api.ts";
import { FrameReader, type Frame } from "./frames.ts";
import type { Network } from "./network.ts";

export interface Ready { header: Header; bitmap: ImageBitmap | null }

export interface LoaderOptions {
  open(unit: number, forward: boolean, signal: AbortSignal): Promise<ReadableStream<Uint8Array>>;
  decode(image: Uint8Array): Promise<ImageBitmap | null>;
  /** Called when a unit becomes ready, and with an error when the one at the reading position cannot be loaded. */
  changed(error?: Error): void;
  /** Units loaded ahead of the one on screen. */
  ahead: number;
  /** Limit in bytes for decoded units that wait to be shown. The next one is decoded in any case. */
  decoded: number;
  /** Limit in bytes for prepared pages that are kept for going back. */
  keep: number;
  /** An unread stream is closed after this time, in ms. */
  idle: number;
  /** Not given when the server is on this computer. */
  network?: Pick<Network, "turned" | "received" | "finished">;
}

interface Active { ctl: AbortController; forward: boolean; next: number; wake: () => void }

/**
 * Keeps the units around the reading position ready. One stream carries units in reading order. When the wanted
 * unit is not coming next on that stream, such as after a jump, a new stream starts at that unit.
 */
export class Loader {
  #o: LoaderOptions;
  #frames = new Map<number, Frame>();
  #ready = new Map<number, Ready>();
  #decoding = new Set<number>();
  /** The unit at the reading position once it was handed over. It is not decoded again while the position stays. */
  #taken = -1;
  #active: Active | null = null;
  #version = 0;
  #at = 0;
  #forward = true;
  #count = 0;

  constructor(options: LoaderOptions) {
    this.#o = options;
  }

  /** Sets the unit to show next and the number of units in the list. */
  move(at: number, forward: boolean, count: number) {
    if (at !== this.#at) this.#o.network?.turned();
    if (at !== this.#taken) this.#taken = -1;
    this.#at = at;
    this.#forward = forward;
    this.#count = count;
    this.#update();
  }

  /** Forgets everything, because pages have to be prepared differently. */
  reset() {
    this.#version++;
    this.#stop();
    this.#frames.clear();
    for (const r of this.#ready.values()) r.bitmap?.close();
    this.#ready.clear();
    this.#decoding.clear();
    this.#taken = -1;
  }

  /** Starts a new stream for the pages that are not here yet, because `open` asks for something else now. */
  restart() {
    this.#stop();
    this.#update();
  }

  /** Whether nothing is being loaded that is wanted now. */
  get isComplete() {
    return !this.#active || this.#window().every((u) => this.#frames.has(u));
  }

  /** Whether loading ended before this unit after a failure. It goes on at the next move. */
  isStuckBefore(unit: number) {
    return !this.#active && !this.#frames.has(unit) && this.#window().includes(unit);
  }

  /** Replaces a page for the next time it is shown. */
  keep(frame: Frame) {
    this.#frames.set(frame.header.unit, frame);
  }

  has(unit: number) {
    return this.#ready.has(unit);
  }

  /** Hands over a ready unit. The caller owns its bitmap. */
  take(unit: number): Ready | undefined {
    const r = this.#ready.get(unit);
    this.#ready.delete(unit);
    if (r) this.#taken = unit;
    return r;
  }

  #stop() {
    this.#active?.ctl.abort();
    this.#active?.wake();
    this.#active = null;
  }

  /** The wanted units, most important first. */
  #window() {
    const step = this.#forward ? 1 : -1;
    const list = Array.from({ length: this.#o.ahead + 1 }, (_, i) => this.#at + i * step);
    return list.filter((u) => u >= 0 && u < this.#count);
  }

  /** The wanted units that fit into the limit for decoded ones. */
  #decodable() {
    let bytes = 0;
    return this.#window().filter((u, i) => {
      const { w, h } = this.#frames.get(u)?.header ?? { w: 0, h: 0 };
      if (u !== this.#taken) bytes += w * h * 4;
      return i < 2 || bytes <= this.#o.decoded;
    });
  }

  #update() {
    const wanted = this.#window(), decodable = this.#decodable();
    for (const [unit, r] of this.#ready) {
      if (decodable.includes(unit)) continue;
      r.bitmap?.close();
      this.#ready.delete(unit);
    }
    for (const u of decodable) this.#decode(u);
    this.#trim(wanted);

    const missing = wanted.find((u) => !this.#frames.has(u));
    if (missing === undefined) return;
    const a = this.#active;
    if (a && a.forward === this.#forward && this.#isComing(a, missing)) a.wake();
    else this.#start(missing);
  }

  /** Whether reading on is faster than starting a new stream at the unit. */
  #isComing(a: Active, unit: number) {
    const distance = (unit - a.next) * (a.forward ? 1 : -1);
    return distance >= 0 && distance <= this.#o.ahead;
  }

  #decode(unit: number) {
    const f = this.#frames.get(unit);
    if (!f || unit === this.#taken || this.#ready.has(unit) || this.#decoding.has(unit)) return;
    this.#decoding.add(unit);
    const version = this.#version;
    const done = f.image.length ? this.#o.decode(f.image) : Promise.resolve(null);
    void done.then((bitmap) => {
      if (version !== this.#version) return bitmap?.close();
      this.#decoding.delete(unit);
      if (!this.#decodable().includes(unit)) return bitmap?.close();
      this.#ready.set(unit, { header: f.header, bitmap });
      this.#o.changed();
    });
  }

  #trim(wanted: number[]) {
    let size = 0;
    for (const f of this.#frames.values()) size += f.image.length;
    const far = [...this.#frames.keys()].filter((u) => !wanted.includes(u));
    far.sort((a, b) => Math.abs(b - this.#at) - Math.abs(a - this.#at));
    for (const u of far) {
      if (size <= this.#o.keep) return;
      size -= this.#frames.get(u)!.image.length;
      this.#frames.delete(u);
    }
  }

  #start(unit: number) {
    this.#stop();
    const a: Active = { ctl: new AbortController(), forward: this.#forward, next: unit, wake: () => {} };
    this.#active = a;
    void this.#run(a).catch((e: unknown) => {
      if (this.#active !== a) return;
      this.#active = null;
      if (!this.#frames.has(this.#at)) this.#o.changed(e instanceof Error ? e : new Error(String(e)));
    });
  }

  async #run(a: Active) {
    const { network } = this.#o;
    const frames = new FrameReader(await this.#o.open(a.next, a.forward, a.ctl.signal), network && ((...part) => network.received(...part)));
    while (this.#active === a) {
      const needed = this.#window().some((u) => !this.#frames.has(u) && this.#isComing(a, u));
      if (!needed) {
        const woken = await new Promise<boolean>((ok) => {
          const timer = setTimeout(() => ok(false), this.#o.idle);
          a.wake = () => { clearTimeout(timer); ok(true); };
        });
        if (!woken && this.#active === a) this.#stop();
        continue;
      }
      const f = await frames.next();
      if (this.#active !== a) return;
      if (!f) throw new Error(t("the page stream ended early"));
      a.next += a.forward ? 1 : -1;
      this.#frames.set(f.header.unit, f);
      network?.finished(f.image.length);
      this.#update();
    }
  }
}
