import { adjustPanel } from "./adjust-panel.ts";
import { BookSettingsPart } from "./book-settings.ts";
import type { Action } from "./keys.ts";
import type { Reader, ViewSettings } from "./reader.ts";
import { SessionPart } from "./session.ts";
import { TouchPart } from "./touch.ts";

export interface Panel {
  label: string;
  /** Its keys open the panel. */
  action: Action;
  element: HTMLElement;
}

/** A feature that follows the reader, such as history or the image adjustments. */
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
  (reader) => new SessionPart(reader),
  (reader) => new BookSettingsPart(reader),
  adjustPanel,
  (reader) => new TouchPart(reader),
];
