import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import type { ConvKey } from "./api";

// Attaching files to a message (DESIGN.md 4.17.5, ADR-0064). Mirrors
// `src-tauri/src/attach_commands.rs`. Rust holds the files: the window gets a token, the name,
// the size, the number of lines and the first lines, and never a path. It can later send only
// the token back (`{ kind: "file", id }` in `Send.refs`).

export interface AttachedFile {
  /** The token Rust gave the file. */
  id: string;
  /** An image has no lines and no head; its pixels come from `AttachApi.image`. */
  kind: "file" | "image" | "pdf";
  /** Only for an image. */
  mediaType?: string;
  /** The base name. */
  name: string;
  size: number;
  lines: number;
  /** The first lines, for the card's preview. */
  head: string[];
}

export type AttachRefusal =
  | "directory"
  | "image_too_large"
  | "binary"
  | "too_large"
  | "empty"
  | "unreadable"
  | "no_vision";

export interface AttachRefused {
  name: string;
  reason: AttachRefusal;
  /** The model that takes no images, for `no_vision`. */
  model?: string | null;
}

export interface AttachResult {
  files: AttachedFile[];
  refused: AttachRefused[];
}

/** Where the pointer is while files are dragged over the window, in physical pixels. */
export interface DragPoint {
  phase: "over" | "leave";
  x: number;
  y: number;
}

export type DropResult = AttachResult & { x: number; y: number };

export interface AttachApi {
  /**
   * Opens the system file dialog and attaches the files to the conversation of `key` (a tab key,
   * or null for the general one), like the other AI commands. An empty result means it was closed.
   */
  pick: (key: ConvKey) => Promise<AttachResult>;
  /**
   * Names the tab shown now. Files dropped from the OS reach Rust without a key, so Rust attaches
   * them to the tab named last. One window, one target.
   */
  setTarget: (key: ConvKey) => Promise<void>;
  /**
   * The pixels of an image of the tab `key`, or `null` when the app does not hold it (removed, of
   * another tab, or from before a restart). For the thumbnail and the preview (ADR-0063 I7).
   */
  image: (key: ConvKey, id: string) => Promise<ArrayBuffer | null>;
  /** The person removed an image card: the app lets go of its pixels. */
  release: (key: ConvKey, id: string) => Promise<void>;
  onDrag: (handler: (point: DragPoint) => void) => Promise<() => void>;
  onDrop: (handler: (drop: DropResult) => void) => Promise<() => void>;
}

const NOTHING: AttachResult = { files: [], refused: [] };

export const liveAttachApi: AttachApi = {
  pick: async (key) => {
    try {
      return await invoke<AttachResult>("attach_pick", { key });
    } catch {
      return { files: [], refused: [] };
    }
  },
  setTarget: async (key) => {
    try {
      await invoke("attach_set_target", { key });
    } catch {
      // No Tauri (a plain browser): there is no drop to route.
    }
  },
  image: async (key, id) => {
    try {
      return await invoke<ArrayBuffer>("attach_image_bytes", { key, id });
    } catch {
      return null;
    }
  },
  release: async (key, id) => {
    try {
      await invoke("attach_release", { key, id });
    } catch {
      // Nothing held, or no Tauri.
    }
  },
  onDrag: (handler) => subscribe<DragPoint>("attach-drag", handler),
  onDrop: (handler) => subscribe<DropResult>("attach-drop", handler),
};

/** A listener that cannot be set up (no Tauri, as in a plain browser) is a no-op, not an error. */
async function subscribe<T>(event: string, handler: (payload: T) => void): Promise<() => void> {
  try {
    return await listen<T>(event, (e) => handler(e.payload));
  } catch {
    return () => undefined;
  }
}

/** An in-memory `AttachApi` for tests: the test picks, drags and drops by hand. */
export function fakeAttachApi() {
  let drag: ((point: DragPoint) => void) | null = null;
  let drop: ((result: DropResult) => void) | null = null;
  const fake = {
    next: NOTHING as AttachResult,
    picks: 0,
    /** The key of each pick, in order. */
    pickedFor: [] as ConvKey[],
    /** Each drop target the window named, in order. */
    targets: [] as ConvKey[],
    /** The pixels `image` answers, by token; a token not here is gone. */
    pixels: new Map<string, ArrayBuffer>(),
    /** The tokens released, in order. */
    released: [] as string[],
    api: {
      image: async (_key, id): Promise<ArrayBuffer | null> => fake.pixels.get(id) ?? null,
      release: async (_key, id) => {
        fake.released.push(id);
      },
      pick: async (key): Promise<AttachResult> => {
        fake.picks += 1;
        fake.pickedFor.push(key);
        return fake.next;
      },
      setTarget: async (key) => {
        fake.targets.push(key);
      },
      onDrag: async (handler) => {
        drag = handler;
        return () => {
          drag = drag === handler ? null : drag;
        };
      },
      onDrop: async (handler) => {
        drop = handler;
        return () => {
          drop = drop === handler ? null : drop;
        };
      },
    } satisfies AttachApi,
    drag: (point: DragPoint) => drag?.(point),
    drop: (result: DropResult) => drop?.(result),
  };
  return fake;
}
