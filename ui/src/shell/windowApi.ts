// The window calls the title bar makes (DESIGN.md 3.1.4). Each call looks the
// window up when it is made, so outside the real app (a test, the browser
// preview) it fails as a rejected promise the callers handle, not at import.
import { getCurrentWindow } from "@tauri-apps/api/window";

export type ResizeDirection =
  | "North"
  | "South"
  | "East"
  | "West"
  | "NorthEast"
  | "NorthWest"
  | "SouthEast"
  | "SouthWest";

export interface WindowApi {
  minimize: () => Promise<void>;
  toggleMaximize: () => Promise<void>;
  close: () => Promise<void>;
  isMaximized: () => Promise<boolean>;
  /** Calls `handler` whenever the window changes size. Resolves to a stop function. */
  onResized: (handler: () => void) => Promise<() => void>;
  startDragging: () => Promise<void>;
  startResizeDragging: (direction: ResizeDirection) => Promise<void>;
}

export const tauriWindow: WindowApi = {
  minimize: async () => getCurrentWindow().minimize(),
  toggleMaximize: async () => getCurrentWindow().toggleMaximize(),
  close: async () => getCurrentWindow().close(),
  isMaximized: async () => getCurrentWindow().isMaximized(),
  onResized: async (handler) => getCurrentWindow().onResized(() => handler()),
  startDragging: async () => getCurrentWindow().startDragging(),
  startResizeDragging: async (d) => getCurrentWindow().startResizeDragging(d),
};
