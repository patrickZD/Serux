import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import "./terminal.css";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { openTerminal, type ByteSink, type TerminalConnection } from "./channel";
import { recordApi, type RecordApi } from "../export/api";
import { RecordViewer } from "../export/RecordViewer";
import { PasteGuard, needsConfirmation } from "./PasteGuard";
import { SearchBar } from "./SearchBar";
import { TimeGutter } from "./TimeGutter";
import type { Match } from "./search";
import { readTerminalTheme } from "./theme";
import { useTimeColumn } from "./useTimeColumn";
import { ViewSwitch, viewRequest, type ViewChoice } from "./ViewSwitch";

/**
 * How a panel takes hold of a connection it does not own. Resolves with the
 * connection and whether the earlier output was cut short.
 */
export type AttachConnection = (
  connectionId: string,
  sink: ByteSink,
) => Promise<{ connection: TerminalConnection; truncated: boolean }>;

/** Lines kept above the screen (`<SCROLLBACK_LINES>`, F-TERM-02). Older lines are in the session record. */
export const SCROLLBACK_LINES = 10000;
const DEFAULT_FONT_SIZE = 13;

/** The text of every line in the terminal's buffer, for searching. */
function bufferLines(term: Terminal): string[] {
  const buffer = term.buffer.active;
  const out: string[] = [];
  for (let y = 0; y < buffer.length; y += 1) {
    out.push(buffer.getLine(y)?.translateToString(true) ?? "");
  }
  return out;
}

/**
 * One terminal wired to a backend session (T19, ADR-0013, DESIGN.md 4.15).
 * Received bytes go straight into the xterm instance and typed input goes
 * straight back, so terminal output never passes through React state.
 */
export function TerminalPanel({
  connectionId,
  timestamps = true,
  banner,
  attach,
  scrollbackLines = SCROLLBACK_LINES,
  fontSize = DEFAULT_FONT_SIZE,
  records = recordApi,
}: {
  connectionId: string;
  /** Lines kept above the screen (settings, DESIGN.md 4.13.1). Applied live. */
  scrollbackLines?: number;
  /** Terminal font size in px (settings). Applied live. */
  fontSize?: number;
  /** Show the host receive time of each line (F-SER-05). */
  timestamps?: boolean;
  /**
   * Text printed once at the top when the session opens (DESIGN.md 3.1.3). It
   * goes to the screen only: not to the device, and not to the session record,
   * which keeps the bytes that travelled (RL-16). Read when the session opens,
   * so changing it later does not print it again.
   */
  banner?: string;
  /**
   * Take hold of a connection something else already opened and owns, such as a
   * serial port opened from the dialog. Without it the panel opens its own demo
   * session and closes it when it goes away.
   *
   * With it the panel never closes the connection: leaving a tab, or React
   * unmounting and mounting the panel again, must not close a real serial port
   * under the person's hands. The owner closes it, from the tab's close button.
   */
  attach?: AttachConnection;
  /** Where the session record is read from, for "search in the session record". */
  records?: RecordApi;
}) {
  const { t } = useTranslation();
  const containerRef = useRef<HTMLDivElement>(null);
  // Only the failure text is state. It is a message about the connection, not
  // terminal output.
  const [failure, setFailure] = useState<string | null>(null);
  // True when what the window missed was cut short; a note, not an error.
  const [cutShort, setCutShort] = useState(false);
  const [view, setView] = useState<ViewChoice>({ mode: "text", charset: "utf8" });
  const [pending, setPending] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  const [searchLines, setSearchLines] = useState<string[]>([]);
  // The text to look for in the session record, when the person asked to.
  const [recordQuery, setRecordQuery] = useState<string | null>(null);
  // The xterm instance and the open connection live outside React state.
  const termRef = useRef<Terminal | null>(null);
  const connectionRef = useRef<TerminalConnection | null>(null);
  // Only a connection the app opened is being recorded; the demo one is not.
  const recording = attach !== undefined;
  const time = useTimeColumn(timestamps);
  // The effect below runs once per connection, so it reads the newest `write`
  // through a ref instead of being rebuilt when the setting changes.
  const writeRef = useRef(time.write);
  writeRef.current = time.write;
  // Read once when the session opens; a later change must not print it again.
  const bannerRef = useRef(banner);
  bannerRef.current = banner;
  // Like the banner, read when the connection is taken, not on every render.
  const attachRef = useRef(attach);
  attachRef.current = attach;
  // The effect that makes the terminal runs once per connection, so it reads the
  // settings of the moment; later changes are applied by the effect further down.
  const settingsRef = useRef({ scrollbackLines, fontSize });
  settingsRef.current = { scrollbackLines, fontSize };
  const fitRef = useRef<FitAddon | null>(null);

  useEffect(() => {
    const container = containerRef.current;
    if (container === null) {
      return;
    }
    const term = new Terminal({
      cursorBlink: true,
      theme: readTerminalTheme(),
      scrollback: settingsRef.current.scrollbackLines,
      fontSize: settingsRef.current.fontSize,
    });
    termRef.current = term;
    const fit = new FitAddon();
    fitRef.current = fit;
    term.loadAddon(fit);
    term.open(container);
    fit.fit();
    term.focus();

    let disposed = false;
    let connection: TerminalConnection | null = null;
    const encoder = new TextEncoder();

    // Nothing is sent before the session is open. Input typed in that short
    // window is dropped, because the device cannot receive it yet either.
    // Ctrl+F opens the search bar and is not sent to the device. Every other
    // key, including Ctrl+C, goes through to the terminal as usual.
    term.attachCustomKeyEventHandler((event) => {
      if (event.type === "keydown" && event.ctrlKey && !event.shiftKey && event.key.toLowerCase() === "f") {
        setSearchLines(bufferLines(term));
        setSearching(true);
        return false;
      }
      return true;
    });

    const dataListener = term.onData((text) => {
      void connection?.input(encoder.encode(text));
    });
    const resizeListener = term.onResize(({ rows, cols }) => {
      void connection?.resize(rows, cols);
    });
    // Scrolling moves the viewport without any new bytes, so the column follows it.
    const scrollListener = term.onScroll(() => time.refresh(term));
    // A paste of several lines would run several commands at once, so it is held
    // until the user confirms (F-TERM-03). Capture phase: it runs before xterm's
    // own paste handler, which is then not reached.
    const onPaste = (event: Event) => {
      const text = (event as ClipboardEvent).clipboardData?.getData("text") ?? "";
      if (needsConfirmation(text)) {
        event.preventDefault();
        event.stopPropagation();
        setPending(text);
      }
    };
    container.addEventListener("paste", onPaste, true);

    const onWindowResize = () => fit.fit();
    window.addEventListener("resize", onWindowResize);

    // Repaint when the theme switches between dark and light (ADR-0019).
    const observer = new MutationObserver(() => {
      term.options.theme = readTerminalTheme();
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });

    // With a banner, bytes that arrive before the session is confirmed open are
    // held, so the banner is always the first thing on the screen. Without one
    // nothing is held and bytes go straight through, as before.
    const bannerText = bannerRef.current;
    let ready = bannerText === undefined;
    let held: Array<[Uint8Array, number]> = [];

    const sink: ByteSink = (bytes, receivedAtMs) => {
      if (!ready) {
        held.push([bytes, receivedAtMs]);
        return;
      }
      writeRef.current(term, bytes, receivedAtMs);
    };
    // Someone else's connection is attached and left alone; our own is opened and
    // closed with the panel.
    const taking = attachRef.current;
    const owned = taking === undefined;
    (taking === undefined
      ? openTerminal(connectionId, sink).then((c) => ({ connection: c, truncated: false }))
      : taking(connectionId, sink)
    )
      .then(({ connection: opened, truncated }) => {
        if (disposed) {
          // The panel went away while the session was opening. A session this
          // panel opened is closed, or the backend would keep one nobody can
          // see. One it was only handed is not ours to close.
          if (owned) {
            void opened.close();
          }
          return;
        }
        setCutShort(truncated);
        connection = opened;
        connectionRef.current = opened;
        if (bannerText !== undefined) {
          // Straight to xterm, not through the time column: the banner is not
          // something the device sent, so it has no receive time (RL-16).
          term.write(new TextEncoder().encode(bannerText));
          ready = true;
          for (const [bytes, at] of held) {
            writeRef.current(term, bytes, at);
          }
          held = [];
        }
        void opened.resize(term.rows, term.cols);
      })
      .catch((reason: unknown) => {
        held = [];
        if (!disposed) {
          setFailure(reason instanceof Error ? reason.message : String(reason));
        }
      });

    return () => {
      disposed = true;
      container.removeEventListener("paste", onPaste, true);
      window.removeEventListener("resize", onWindowResize);
      observer.disconnect();
      dataListener.dispose();
      resizeListener.dispose();
      scrollListener.dispose();
      if (owned) {
        void connection?.close();
      }
      connectionRef.current = null;
      termRef.current = null;
      fitRef.current = null;
      term.dispose();
    };
  }, [connectionId]);

  // A change in the settings reaches a terminal that is already open. A new font
  // size changes how many rows and columns fit, so the layout is fitted again,
  // which also tells the device the new size.
  const appliedRef = useRef({ scrollbackLines, fontSize });
  useEffect(() => {
    const term = termRef.current;
    if (term === null) {
      return;
    }
    const applied = appliedRef.current;
    if (applied.scrollbackLines !== scrollbackLines) {
      term.options.scrollback = scrollbackLines;
    }
    if (applied.fontSize !== fontSize) {
      term.options.fontSize = fontSize;
      fitRef.current?.fit();
    }
    appliedRef.current = { scrollbackLines, fontSize };
  }, [scrollbackLines, fontSize]);

  const changeView = (next: ViewChoice) => {
    setView(next);
    // Text written in the old view would sit next to the new one, so start clean.
    termRef.current?.clear();
    time.reset();
    void connectionRef.current?.setView(viewRequest(next));
  };

  const reveal = (match: Match) => {
    const term = termRef.current;
    if (term === null) {
      return;
    }
    term.scrollToLine(match.line);
    term.select(match.start, match.line, match.end - match.start);
  };

  const confirmPaste = () => {
    const text = pending;
    setPending(null);
    termRef.current?.focus();
    if (text === null) {
      return;
    }
    // A serial connection sends the lines with its own line ending and pauses.
    // Anything the backend does not manage is typed as before: xterm sends it
    // through `onData`, the same path as typing.
    const typeIt = () => termRef.current?.paste(text);
    const connection = connectionRef.current;
    if (connection === null) {
      typeIt();
      return;
    }
    connection
      .paste(text)
      .then((handled) => {
        if (!handled) {
          typeIt();
        }
      })
      .catch((reason: unknown) => {
        setFailure(reason instanceof Error ? reason.message : String(reason));
      });
  };

  const cancelPaste = () => {
    setPending(null);
    termRef.current?.focus();
  };

  const closeSearch = () => {
    setSearching(false);
    termRef.current?.focus();
  };

  const closeRecord = () => {
    setRecordQuery(null);
    termRef.current?.focus();
  };

  return (
    <div style={{ height: "100%", position: "relative" }}>
      <ViewSwitch value={view} onChange={changeView} />
      {pending !== null && (
        <PasteGuard text={pending} onConfirm={confirmPaste} onCancel={cancelPaste} />
      )}
      {searching && (
        <SearchBar
          lines={searchLines}
          onReveal={reveal}
          onClose={closeSearch}
          onSearchRecord={recording ? setRecordQuery : undefined}
        />
      )}
      {recordQuery !== null && (
        <RecordViewer api={records} connectionId={connectionId} initialQuery={recordQuery} onClose={closeRecord} />
      )}
      <div className="srx-termrow">
        {timestamps && (
          <TimeGutter
            rows={time.column.rows}
            firstLine={time.column.firstLine}
            stamps={time.column.stamps}
            rowHeightPx={time.column.rowHeightPx}
            zoneOffsetMinutes={-new Date().getTimezoneOffset()}
            hidden={time.column.alternate || time.column.rows === 0}
          />
        )}
        {/* Where the focus is in the terminal, for the key bindings (DESIGN.md 4.19.1). */}
        <div
          ref={containerRef}
          data-testid="terminal"
          data-focus-scope="terminal"
          style={{ height: "100%", flex: 1 }}
        />
      </div>
      {failure !== null && (
        <div role="alert">
          {t("terminal.unavailable")}: {failure}
        </div>
      )}
      {cutShort && <div role="status">{t("shell.lostScreen")}</div>}
    </div>
  );
}
