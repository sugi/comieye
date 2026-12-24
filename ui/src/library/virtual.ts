import { el } from "../dom.ts";

interface Options<T> {
  /** Number of items side by side and the height of a row, for this width. */
  shape(width: number): { columns: number; height: number };
  /** `undefined` while the item is not loaded. */
  get(index: number): T | undefined;
  make(item: T | undefined): HTMLElement;
  /** Called for every item on screen whenever something changed. */
  update?(e: HTMLElement, index: number): void;
  /** Called with the range in view. */
  viewed?(first: number, end: number): void;
}

/** An item of the first row in view, and how much of that row is scrolled out. */
export interface Position { index: number; hidden: number }
export const TOP: Position = { index: 0, hidden: 0 };

const MORE_ROWS = 2;

/** A scrolling box that has elements only for the items in view. All rows have the same height. */
export class Virtual<T extends object> {
  element = el("div", { className: "virtual", tabIndex: 0 });
  columns = 1;
  #options: Options<T>;
  #space = el("div");
  #height = 1;
  #count = 0;
  #shown = new Map<T | number, HTMLElement>();
  #size = "";
  /** The item that `set` was asked for, and where that led. It need not be the first of its row. */
  #asked = { index: 0, top: 0 };
  #observer = new ResizeObserver(() => this.#resize());

  constructor(options: Options<T>) {
    this.#options = options;
    this.element.append(this.#space);
    this.element.addEventListener("scroll", () => this.render());
  }

  /** Call this once the element is in the document. */
  start(count: number, position = TOP) {
    this.#measure();
    this.set(count, position);
    this.#observer.observe(this.element);
  }

  stop() {
    this.#observer.disconnect();
  }

  get position(): Position {
    const top = this.element.scrollTop, row = Math.floor(top / this.#height), { index } = this.#asked;
    // Otherwise the rows would drift when items are added before them in parts that do not fill a row.
    const isSame = top === this.#asked.top && Math.floor(index / this.columns) === row;
    return { index: isSame ? index : row * this.columns, hidden: top - row * this.#height };
  }

  set(count: number, { index, hidden }: Position = this.position) {
    this.#count = count;
    this.#space.style.height = `${Math.ceil(count / this.columns) * this.#height}px`;
    index = Math.max(index, 0);
    this.element.scrollTop = Math.floor(index / this.columns) * this.#height + hidden;
    this.#asked = { index, top: this.element.scrollTop };
    this.render();
  }

  isInView(index: number) {
    const top = Math.floor(index / this.columns) * this.#height - this.element.scrollTop;
    return top > -this.#height && top < this.element.clientHeight;
  }

  /** Scrolls as little as needed to show the whole item. */
  reveal(index: number) {
    const top = Math.floor(index / this.columns) * this.#height, box = this.element;
    box.scrollTop = Math.max(Math.min(box.scrollTop, top), top + this.#height - box.clientHeight);
    this.render();
  }

  render() {
    const { get, make, update, viewed } = this.#options, { scrollTop, clientHeight, clientWidth } = this.element;
    const first = Math.floor(scrollTop / this.#height) * this.columns;
    const end = Math.ceil((scrollTop + clientHeight) / this.#height) * this.columns;
    const more = MORE_ROWS * this.columns, width = clientWidth / this.columns;
    const unused = new Map(this.#shown);
    for (let i = Math.max(first - more, 0); i < Math.min(end + more, this.#count); i++) {
      const item = get(i), key = item ?? i;
      let e = this.#shown.get(key);
      if (!e) {
        e = make(item);
        this.#shown.set(key, e);
        this.#space.append(e);
      }
      unused.delete(key);
      Object.assign(e.style, { left: `${i % this.columns * width}px`, top: `${Math.floor(i / this.columns) * this.#height}px`,
        width: `${width}px`, height: `${this.#height}px` });
      update?.(e, i);
    }
    for (const [key, e] of unused) {
      this.#shown.delete(key);
      // The browser would go on loading it.
      e.querySelector("img")?.removeAttribute("src");
      e.remove();
    }
    viewed?.(first, end);
  }

  #measure() {
    const { clientWidth, clientHeight } = this.element;
    this.#size = `${clientWidth} ${clientHeight}`;
    ({ columns: this.columns, height: this.#height } = this.#options.shape(clientWidth));
  }

  #resize() {
    const { clientWidth, clientHeight } = this.element, at = this.position;
    if (!clientWidth || this.#size === `${clientWidth} ${clientHeight}`) return;
    this.#measure();
    this.set(this.#count, at);
  }
}
