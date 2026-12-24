import type { Placed } from "./api.ts";

/** Added to the page by `bench/run`. See `bench/page.js`. */
export interface Bench {
  attach(reader: { units: number[][]; reset(): void; prepare(unit: number): Promise<void> }): void;
  onShown(unit: number, pages: Placed[], canvas: HTMLCanvasElement): void;
}

export const bench = (globalThis as { comieyeBench?: Bench }).comieyeBench;
