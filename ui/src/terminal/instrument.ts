import type { ByteSink } from "./channel";
import type { StatsStore } from "./connectionStats";
import type { AttachConnection } from "./TerminalPanel";

/**
 * Wraps how a panel takes a connection so the window counts what passes through
 * it (DESIGN.md 3.1.15). RX is what the sink receives. The frames are display
 * bytes, so in HEX view their size is the dump's, not the device's: they are not
 * added to the total, only noted as data. TX is what the window sends: typed
 * bytes, and pasted text when the backend handled it (its line ending and pauses
 * are added there, so that count is the text alone).
 */
export function instrumentAttach(
  attach: AttachConnection,
  id: string,
  stats: StatsStore,
  isHex: () => boolean,
  now: () => number = Date.now,
): AttachConnection {
  return async (connectionId, sink) => {
    const counted: ByteSink = (bytes, receivedAtMs) => {
      stats.rx(id, bytes.length, now(), !isHex());
      sink(bytes, receivedAtMs);
    };
    const { connection, truncated } = await attach(connectionId, counted);
    const encoder = new TextEncoder();
    return {
      truncated,
      connection: {
        ...connection,
        async input(bytes) {
          await connection.input(bytes);
          stats.tx(id, bytes.length);
        },
        async paste(text) {
          const handled = await connection.paste(text);
          if (handled) {
            stats.tx(id, encoder.encode(text).length);
          }
          return handled;
        },
        async resize(rows, cols) {
          stats.size(id, cols, rows);
          await connection.resize(rows, cols);
        },
      },
    };
  };
}
