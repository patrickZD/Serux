// Local terminals: the shells this computer can start, and opening one
// (DESIGN.md 4.17, ADR-0049). Mirrors `src-tauri/src/local_shell.rs`.
import { invoke } from "@tauri-apps/api/core";

import { asOpenFailure, type EarlyBytes } from "../serial/api";
import { newByteChannel, type ByteChannel, type ByteSink } from "../terminal/channel";

/** One entry of the list of shells, as the window shows it. */
export interface LaunchItemView {
  /** Stable across runs: `pwsh`, `cmd`, `wsl:ubuntu-24.04`. */
  id: string;
  /** The default tab name, such as `Local pwsh`. Not translated: it is a program name. */
  label: string;
}

/**
 * The shells this computer can start. The backend only looks at the path and the
 * registry, so this is cheap. When it cannot answer, the list is empty and the
 * entries that open a local terminal are disabled (DESIGN.md 3.1.17).
 */
export async function listLaunchItems(): Promise<LaunchItemView[]> {
  try {
    return await invoke<LaunchItemView[]>("local_shell_items");
  } catch {
    return [];
  }
}

/** A local terminal the backend has started, and the screen stream it made for it. */
export interface OpenedLocalShell {
  connectionId: string;
  /** The tab name. */
  label: string;
  /** The program, shown in the close prompt. */
  target: string;
  bytes: ByteChannel;
  /** What arrived while the open call was still returning, oldest first. */
  early: readonly EarlyBytes[];
  /** Hand the live stream to `sink`. The bytes in `early` are the caller's to show first. */
  takeOver(sink: ByteSink): void;
}

/** The size a shell starts at. The panel sends the real size once it is fitted. */
const START_SIZE = { cols: 80, rows: 24 };

/**
 * Start the shell `itemId`. The window makes the channel and hands it to the
 * backend, as for a serial port, so a shell that prints before the tab exists
 * loses nothing: it is kept in `early`. A failure rejects with an `OpenFailure`
 * whose `kind` is `unknownItem` or `spawnFailed`.
 */
export async function openLocalShell(
  itemId: string,
  size: { cols: number; rows: number } = START_SIZE,
  /** Called with a frame that reaches the channel after the open failed. Tests use it. */
  onStray: ByteSink = () => {},
): Promise<OpenedLocalShell> {
  const early: EarlyBytes[] = [];
  let live: ByteSink | null = null;
  let failed = false;
  const bytes = newByteChannel((b, at) => {
    if (failed) {
      onStray(b, at);
    } else if (live === null) {
      early.push({ bytes: b, receivedAtMs: at });
    } else {
      live(b, at);
    }
  });
  try {
    const opened = await invoke<{ connectionId: string; label: string; target: string; token: number }>(
      "local_shell_open",
      { item: itemId, cols: size.cols, rows: size.rows, onData: bytes.channel },
    );
    return {
      connectionId: opened.connectionId,
      label: opened.label,
      target: opened.target,
      bytes,
      early,
      takeOver(next) {
        live = next;
      },
    };
  } catch (reason) {
    failed = true;
    bytes.stop();
    throw asOpenFailure(reason);
  }
}

const FAILURE_KEYS: Readonly<Record<string, string>> = {
  spawnFailed: "shell.localFailure.spawnFailed",
  unknownItem: "shell.localFailure.unknownItem",
};

/**
 * The sentence for a failed open in the person's language. The backend's
 * `message` is English and is never shown; an unknown kind gets a generic line.
 */
export function localFailureWords(kind: string, t: (key: string) => string): string {
  return t(FAILURE_KEYS[kind] ?? "shell.localFailure.other");
}
