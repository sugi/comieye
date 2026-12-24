import { adjustPanel } from "./adjust-panel.ts";
import type { Reader, ViewSettings } from "./reader.ts";

export interface Panel {
  label: string;
  /** Lower-case letter that opens the panel. */
  key: string;
  element: HTMLElement;
}

/** A feature that follows the reader, such as history or the brightness panel. */
export interface ReaderPart {
  panel?: Panel;
  /** Pages were just put on screen. Must be quick, because it runs for each page of a held key. */
  shown?(pages: number[]): void;
  /** The reader changed how pages are shown. */
  changed?(settings: Partial<ViewSettings>): void;
  close?(): void;
}

/** One line per feature. */
export const parts: ((reader: Reader) => ReaderPart)[] = [
  adjustPanel,
];
