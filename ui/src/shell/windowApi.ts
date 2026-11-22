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

/** Holding the window open while a question is asked (DESIGN.md 3.1.16). */
export interface CloseGuardApi {
  /**
   * Calls `handler` when the window is asked to close, before it does. The
   * handler may call `prevent` to keep it open. Resolves to a stop function.
   * Letting the close through ends the window, which needs `core:window:allow-destroy`.
   */
  onCloseRequested: (handler: (prevent: () => void) => void | Promise<void>) => Promise<() => void>;
}

export const tauriWindow: WindowApi & CloseGuardApi = {
  minimize: async () => getCurrentWindow().minimize(),
  toggleMaximize: async () => getCurrentWindow().toggleMaximize(),
  close: async () => getCurrentWindow().close(),
  isMaximized: async () => getCurrentWindow().isMaximized(),
  onCloseRequested: async (handler) =>
    getCurrentWindow().onCloseRequested(async (event) => {
      await handler(() => event.preventDefault());
    }),
  onResized: async (handler) => getCurrentWindow().onResized(() => handler()),
  startDragging: async () => getCurrentWindow().startDragging(),
  startResizeDragging: async (d) => getCurrentWindow().startResizeDragging(d),
};
