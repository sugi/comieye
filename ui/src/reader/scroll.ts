/** Scrolling within a page that is larger than the window. All values are screen pixels. */

export interface Size { w: number; h: number }
export interface Offset { x: number; y: number }

const STEP = 0.9;

const limit = (v: number, max: number) => Math.min(Math.max(v, 0), Math.max(max, 0));

export function clamp(o: Offset, page: Size, view: Size): Offset {
  return { x: limit(o.x, page.w - view.w), y: limit(o.y, page.h - view.h) };
}

/** Where reading starts (or ends, when going back) on a page. */
export function start(page: Size, view: Size, rtl: boolean, forward: boolean): Offset {
  const right = rtl === forward;
  return clamp({ x: right ? Infinity : 0, y: forward ? 0 : Infinity }, page, view);
}

/** The next part of the page in reading order, or `null` when the page is finished. */
export function advance(o: Offset, page: Size, view: Size, rtl: boolean, forward: boolean): Offset | null {
  const dir = forward ? 1 : -1;
  const down = clamp({ x: o.x, y: o.y + dir * Math.round(view.h * STEP) }, page, view);
  if (Math.abs(down.y - o.y) >= 1) return down;
  const across = (rtl ? -1 : 1) * dir * Math.round(view.w * STEP);
  const side = clamp({ x: o.x + across, y: forward ? 0 : Infinity }, page, view);
  return Math.abs(side.x - o.x) >= 1 ? side : null;
}

/** Top left corner of the page in the window. A page smaller than the window is centred. */
export function place(o: Offset, page: Size, view: Size): Offset {
  const axis = (off: number, p: number, v: number) => (p <= v ? Math.floor((v - p) / 2) : -Math.round(off));
  return { x: axis(o.x, page.w, view.w), y: axis(o.y, page.h, view.h) };
}
