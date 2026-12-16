import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import "./terminal.css";
import { useCallback, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";

import { showBanner } from "./bannerDraw";
import { openTerminal, type ByteSink, type TerminalConnection } from "./channel";
import type { ReferenceCard } from "../ai/references";
import { recordApi, type RecordApi } from "../export/api";
import { RecordViewer } from "../export/RecordViewer";
import { clipboardKey, copyText, readText } from "./clipboard";
import { LINE_HEIGHT, terminalFontFamily } from "./font";
import { registerAiMark } from "./aiMark";
import { ExternalLinksProvider } from "../ai/ExternalLinks";
import { InlineChat } from "./InlineChat";
import { anchorBelow } from "./inlineAnchor";
import { activeGap } from "./inlineGap";
import type { InlineChatHost } from "./useInlineChat";
import { LeaseBanner } from "./LeaseBanner";
import { leaseApi, type LeaseApi } from "./lease";
import { findJumpLine } from "./jump";
import { SelectionBar } from "./SelectionBar";
import { TerminalMenu, type MenuAction } from "./TerminalMenu";
import { PasteGuard, needsConfirmation } from "./PasteGuard";
import { SearchBar } from "./SearchBar";
import type { SearchOptionsState } from "./SearchToggles";
import { TimeGutter } from "./TimeGutter";
import { cellRange, type CellLike, type Match } from "./search";
import { readTerminalTheme } from "./theme";
import { useQuoteActions } from "./useQuoteActions";
import { useSelectionBar } from "./useSelectionBar";
import { useTimeColumn } from "./useTimeColumn";
import { viewRequest, type ViewChoice } from "./ViewSwitch";
import { DEFAULT_VIEW_PREFS } from "./viewPrefs";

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

/**
 * What the menu bar can ask of a terminal: the same actions as its right-click
 * menu. Plain functions, so no terminal output passes through React state.
 */
export interface TerminalCommands {
  copy: () => void;
  paste: () => void;
  find: () => void;
  /**
   * Ask AI / Send to chat on the current selection, for Ctrl+I and Ctrl+L (T65). They return
   * `false`, doing nothing, when there is no selection or nobody to hand a card to, so the key
   * can go on to the device.
   */
  ask: () => boolean;
  send: () => boolean;
  /**
   * Take the connection back from the AI action that holds it (Ctrl+Shift+H, AC-166). Returns
   * `false`, doing nothing, when no action holds it, so the key goes on to the device.
   */
  takeover: () => boolean;
}
const DEFAULT_FONT_SIZE = 13;

/**
 * The tick color on the scrollbar track for an AI command: the theme's cyan (RL-19). The ruler is
 * a canvas, so it gets the resolved value, read each time so a theme switch applies to the next command.
 */
function aiRulerColor(): string {
  return getComputedStyle(document.documentElement).getPropertyValue("--srx-term-ansi-6").trim();
}

/** The text of every line in the terminal's buffer, for searching. */
function bufferLines(term: Terminal): string[] {
  const buffer = term.buffer.active;
  const out: string[] = [];
  for (let y = 0; y < buffer.length; y += 1) {
    out.push(buffer.getLine(y)?.translateToString(true) ?? "");
  }
  return out;
}

/** The cells of one buffer line, to map a search match onto them. */
function lineCells(term: Terminal, y: number): CellLike[] {
  const line = term.buffer.active.getLine(y);
  const out: CellLike[] = [];
  if (line === undefined) {
    return out;
  }
  for (let x = 0; x < line.length; x += 1) {
    const cell = line.getCell(x);
    out.push({ chars: cell?.getChars() ?? "", width: cell?.getWidth() ?? 1 });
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
  timestamps,
  banner,
  attach,
  scrollbackLines = SCROLLBACK_LINES,
  fontSize = DEFAULT_FONT_SIZE,
  records = recordApi,
  lease = leaseApi,
  fontFamily = "",
  view = DEFAULT_VIEW_PREFS.view,
  showTimes = DEFAULT_VIEW_PREFS.showTimes,
  onReference,
  jumpTo = null,
  onCommands,
  inlineChat,
}: {
  connectionId: string;
  /**
   * Text or HEX and the display encoding. Owned above the panel and changed from the
   * status bar (DESIGN.md 3.1.15); a change is applied here.
   */
  view?: ViewChoice;
  /** Whether the time column is shown. Owned above the panel, like `view`. */
  showTimes?: boolean;
  /** Lines kept above the screen (settings, DESIGN.md 4.13.1). Applied live. */
  scrollbackLines?: number;
  /** Terminal font size in px (settings). Applied live. */
  fontSize?: number;
  /**
   * Record the host receive time of each line (F-SER-05). Defaults to `showTimes`: only records
   * when the column is turned on, so the marker bookkeeping does not slow the terminal when the
   * times are not drawn (T198). A caller that wants recording without the column passes this explicitly.
   */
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
  /**
   * A selection quoted from the record: Ask AI (`focusInput`) or Send to chat. Without it the
   * bar offers Copy only. The card carries record line numbers, not screen rows (T60).
   */
  onReference?: (card: ReferenceCard, focusInput: boolean) => void;
  /**
   * Scroll to a quoted row and highlight it, found by its text. A new `nonce` is a new request;
   * `atMs` is the row's receive time in the record, to tell repeats apart.
   */
  jumpTo?: { text: string; atMs: number | null; rows: number; nonce: number } | null;
  /**
   * Hands the owner this panel's copy, paste and find, for the menu bar (S4). Called with
   * `null` when the panel goes away.
   */
  onCommands?: (commands: TerminalCommands | null) => void;
  /**
   * The window's one inline chat (T149): the conversation behind the box under a selection.
   * Without it the box shows the selection and takes text, and does nothing with it.
   */
  inlineChat?: InlineChatHost;
  /** Where the session record is read from, for "search in the session record". */
  records?: RecordApi;
  /** Who holds the connection, and the way to take it back. Tests give a fake. */
  lease?: LeaseApi;
  /** The person's font list for the terminal (settings). Empty means the built-in list. */
  fontFamily?: string;
}) {
  const { t } = useTranslation();
  const containerRef = useRef<HTMLDivElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  // The right-click menu, where it was opened inside the panel. `null` when closed.
  const [menu, setMenu] = useState<{ x: number; y: number; canCopy: boolean } | null>(null);
  // A short note about the clipboard, such as a paste the system refused.
  const [note, setNote] = useState<string | null>(null);
  // Only the failure text is state. It is a message about the connection, not
  // terminal output.
  const [failure, setFailure] = useState<string | null>(null);
  const [pending, setPending] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  const [searchLines, setSearchLines] = useState<string[]>([]);
  // The text to look for in the session record, when the person asked to.
  const [recordQuery, setRecordQuery] = useState<{ text: string; options: SearchOptionsState } | null>(null);
  // The xterm instance and the open connection live outside React state.
  const termRef = useRef<Terminal | null>(null);
  const connectionRef = useRef<TerminalConnection | null>(null);
  // Only a connection the app opened is being recorded; the demo one is not.
  const recording = attach !== undefined;
  // `timestamps` defaults to whether the time column is shown: recording a time marker on
  // every line costs nothing a person asked for until they turn the column on (T198). A
  // caller that wants it recorded without the column drawn still may pass `timestamps` itself.
  const timestampsOn = timestamps ?? showTimes;
  const time = useTimeColumn(timestampsOn);
  const bar = useSelectionBar();
  // The inline chat under a selection (AC-177): the card and the buffer line it hangs under,
  // and the element xterm gave it. Only the card is state; no terminal byte is.
  const [inline, setInline] = useState<{ card: ReferenceCard; line: number } | null>(null);
  const [inlineHost, setInlineHost] = useState<HTMLElement | null>(null);
  // The open box's gap, to make room as the box grows.
  const anchorRef = useRef<{ wantPx: (px: number) => void } | null>(null);
  const fitInline = useCallback((px: number) => anchorRef.current?.wantPx(px), []);
  // The gap the box opened in the rows, for the time column to open the same one.
  const [gapSlide, setGapSlide] = useState<{ px: number } | null>(null);
  const inlineOpen = useRef(false);
  inlineOpen.current = inline !== null;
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
  const settingsRef = useRef({ scrollbackLines, fontSize, fontFamily });
  settingsRef.current = { scrollbackLines, fontSize, fontFamily };
  const fitRef = useRef<FitAddon | null>(null);

  useEffect(() => {
    const container = containerRef.current;
    if (container === null) {
      return;
    }
    const term = new Terminal({
      // A block that blinks while the terminal has the focus, and an outline
      // while it does not, so the cursor is always somewhere on the screen.
      cursorBlink: true,
      cursorStyle: "block",
      cursorInactiveStyle: "outline",
      theme: readTerminalTheme(),
      scrollback: settingsRef.current.scrollbackLines,
      fontSize: settingsRef.current.fontSize,
      fontFamily: terminalFontFamily(settingsRef.current.fontFamily),
      lineHeight: LINE_HEIGHT,
      // The banner card is an xterm decoration, which is proposed API.
      allowProposedApi: true,
      // The scrollbar track doubles as a ruler: a tick where each AI command is (maintainer
      // 2026-12-13). Same width as the slim scrollbar in terminal.css, so the two line up.
      overviewRuler: { width: 10 },
    });
    termRef.current = term;
    const fit = new FitAddon();
    fitRef.current = fit;
    term.loadAddon(fit);
    term.open(container);
    fit.fit();
    term.focus();
    // The chip over the line of a command the AI ran (AC-181).
    const aiMark = registerAiMark(term, { rulerColor: aiRulerColor });

    let disposed = false;
    let connection: TerminalConnection | null = null;
    const encoder = new TextEncoder();

    // Nothing is sent before the session is open. Input typed in that short
    // window is dropped, because the device cannot receive it yet either.
    // Ctrl+F opens the search bar and is not sent to the device. Every other
    // key, including Ctrl+C, goes through to the terminal as usual.
    term.attachCustomKeyEventHandler((event) => {
      // Copy and paste (DESIGN.md 3.1.10). A paste key is left to the browser, which
      // fires a paste event on xterm's input: the same path as any paste, so the
      // multi-line confirmation below still sees it.
      if (event.type === "keydown" && event.key === "Escape" && inlineOpen.current) {
        setInline(null);
        return false;
      }
      if (event.type === "keydown" && event.key === "Escape" && bar.dismissOnEscape(term)) {
        return false;
      }
      const clip = clipboardKey(event, term.hasSelection());
      if (clip === "copy") {
        if (event.type === "keydown") {
          event.preventDefault();
          void copyText(term.getSelection()).then((ok) => {
            if (ok) {
              term.clearSelection();
            }
          });
        }
        return false;
      }
      if (clip === "paste") {
        return false;
      }
      if (event.type === "keydown" && event.ctrlKey && !event.shiftKey && event.key.toLowerCase() === "f") {
        // Cancel the key, or the WebView opens its own find bar next to ours.
        event.preventDefault();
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
    // The menu is for the right mouse button only (maintainer 2026-12-03: it came up while typing,
    // with the mouse untouched). A `contextmenu` the keyboard makes (the Menu key, Shift+F10) has no
    // right button press before it, so a press is what allows one menu. Capture phase: xterm's own
    // mouse handling does not get to hide the press.
    let rightPressed = false;
    const onMouseDown = (event: MouseEvent) => {
      rightPressed = event.button === 2;
    };
    container.addEventListener("mousedown", onMouseDown, true);
    const onContextMenu = (event: MouseEvent) => {
      event.preventDefault();
      if (!rightPressed) {
        return;
      }
      rightPressed = false;
      const panel = panelRef.current?.getBoundingClientRect();
      setMenu({
        x: event.clientX - (panel?.left ?? 0),
        y: event.clientY - (panel?.top ?? 0),
        canCopy: term.hasSelection(),
      });
    };
    container.addEventListener("contextmenu", onContextMenu);
    const unbindBar = bar.bind(term, container, () => panelRef.current);

    const onWindowResize = () => fit.fit();
    window.addEventListener("resize", onWindowResize);
    // The box changes size when the window does, when the device bar is folded,
    // and when this tab is shown after being hidden (it is 0 by 0 while hidden).
    // Fitting there keeps the columns inside the box. A tab that has just become
    // visible takes the keyboard, since that is where the person is about to type.
    let wasHidden = container.clientWidth === 0;
    const boxObserver =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(() => {
            const hidden = container.clientWidth === 0;
            if (!hidden) {
              fit.fit();
              if (wasHidden) {
                term.focus();
                // Output that came while hidden moved the rows; the time column follows now,
                // not at the next output.
                time.refresh(term);
              }
            }
            wasHidden = hidden;
          });
    boxObserver?.observe(container);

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
      // `truncated` from the reattach is not shown: a line under the screen that cannot be
      // acted on is noise (maintainer 2026-12-10); the full record is in the session file.
      .then(({ connection: opened }) => {
        if (disposed) {
          // The panel went away while the session was opening. A session this
          // panel opened is closed, or the backend would keep one nobody can
          // see. One it was only handed is not ours to close.
          if (owned) {
            void opened.close();
          }
          return;
        }
        connection = opened;
        connectionRef.current = opened;
        if (bannerText !== undefined) {
          // Straight to xterm, not through the time column: the banner is not
          // something the device sent, so it has no receive time (RL-16). It is
          // drawn as a card over blank rows, or as plain lines (DESIGN.md 3.1.10).
          showBanner(term, bannerText);
          ready = true;
          for (const [bytes, at] of held) {
            writeRef.current(term, bytes, at);
          }
          held = [];
        }
        // A view chosen before this connection was taken (a panel that mounted late).
        const chosen = viewRef.current;
        if (chosen.mode !== "text" || chosen.charset !== "utf8") {
          void opened.setView(viewRequest(chosen));
        }
        void opened.resize(term.rows, term.cols);
        if (container.clientWidth > 0) {
          term.focus();
        }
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
      container.removeEventListener("contextmenu", onContextMenu);
      container.removeEventListener("mousedown", onMouseDown, true);
      unbindBar();
      window.removeEventListener("resize", onWindowResize);
      boxObserver?.disconnect();
      observer.disconnect();
      dataListener.dispose();
      resizeListener.dispose();
      scrollListener.dispose();
      aiMark.dispose();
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
  const appliedRef = useRef({ scrollbackLines, fontSize, fontFamily });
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
    }
    if (applied.fontFamily !== fontFamily) {
      term.options.fontFamily = terminalFontFamily(fontFamily);
    }
    if (applied.fontSize !== fontSize || applied.fontFamily !== fontFamily) {
      fitRef.current?.fit();
    }
    appliedRef.current = { scrollbackLines, fontSize, fontFamily };
  }, [scrollbackLines, fontSize, fontFamily]);

  // The view comes from above, so a change is noticed here and applied: the
  // backend is told, and the screen starts clean because text written in the old
  // view would sit next to the new one.
  const viewRef = useRef(view);
  viewRef.current = view;
  const appliedView = useRef(view);
  useEffect(() => {
    const before = appliedView.current;
    appliedView.current = view;
    if (before.mode === view.mode && before.charset === view.charset) {
      return;
    }
    termRef.current?.clear();
    time.reset();
    void connectionRef.current?.setView(viewRequest(view));
    // `time.reset` is stable; the effect must run only when the view changes.
  }, [view]);

  const reveal = (match: Match) => {
    const term = termRef.current;
    if (term === null) {
      return;
    }
    term.scrollToLine(match.line);
    // The match is in string offsets; the selection is in cells, which differ
    // after a wide character such as Chinese text.
    const cells = lineCells(term, match.line);
    const at = cellRange(cells, match.start, match.end);
    // The hit is shown by selecting it, which is not the person's selection: no
    // bar with Ask AI, Send to chat and Copy over it.
    bar.withoutBar(() => term.select(at.start, match.line, at.length));
  };

  // The text arrives from the dialog: the person may have corrected it there.
  const confirmPaste = (text: string) => {
    setPending(null);
    termRef.current?.focus();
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

  const showNote = (text: string) => {
    setNote(text);
    window.setTimeout(() => setNote((current) => (current === text ? null : current)), 4000);
  };

  const quote = useQuoteActions({
    termRef,
    connectionId,
    records,
    recording,
    stamps: time.column.stamps,
    selection: bar.selection,
    onReference,
    onInline: (card, line) => setInline({ card, line }),
    setHint: bar.setHint,
    hide: bar.hide,
    note: showNote,
  });

  // Pins the inline chat under its row. Closing, or the row leaving the scrollback, takes it away.
  useEffect(() => {
    const term = termRef.current;
    if (inline === null || term === null) {
      return;
    }
    const anchor = anchorBelow(term, inline.line, setInlineHost, () => setInline(null), (px) => setGapSlide({ px }));
    if (anchor === null) {
      setInline(null);
      return;
    }
    anchorRef.current = anchor;
    return () => {
      anchorRef.current = null;
      anchor.dispose();
      setInlineHost(null);
      setGapSlide(null);
    };
  }, [inline]);

  const closeInline = () => {
    setInline(null);
    termRef.current?.focus();
  };

  // The window has one inline chat (spec Q14). Each box this panel opens starts a
  // conversation for it, and however the box goes (closed, its row gone from the
  // scrollback, another box opened) the conversation ends with it.
  const hostRef = useRef(inlineChat);
  hostRef.current = inlineChat;
  useEffect(() => {
    if (inline === null) {
      return;
    }
    hostRef.current?.open(connectionId);
    return () => hostRef.current?.close(connectionId);
  }, [inline, connectionId]);
  // A box opened in another tab closes this one.
  const owner = inlineChat?.owner;
  useEffect(() => {
    if (owner !== undefined && owner !== connectionId && inlineOpen.current) {
      setInline(null);
    }
  }, [owner, connectionId]);

  // A new request to show a quoted row: find it by its text, scroll, highlight. A row that
  // left the scrollback is said so, not an error.
  const jumpNonce = jumpTo?.nonce;
  useEffect(() => {
    const term = termRef.current;
    if (jumpTo === null || term === null) {
      return;
    }
    const line = findJumpLine(bufferLines(term), jumpTo.text, jumpTo.atMs, time.column.stamps);
    if (line === null) {
      showNote(t("selbar.notOnScreen"));
      return;
    }
    term.scrollToLine(line);
    bar.withoutBar(() => term.select(0, line, term.cols * Math.max(1, jumpTo.rows)));
    // Only a new request acts; the other values are read as they are then.
  }, [jumpNonce]);

  /** Pasted text from the menu goes the same way as a keyboard paste. */
  const pasteText = (text: string) => {
    const term = termRef.current;
    if (term === null || text === "") {
      return;
    }
    if (needsConfirmation(text)) {
      setPending(text);
    } else {
      term.paste(text);
    }
  };

  const runMenu = (action: MenuAction) => {
    const term = termRef.current;
    setMenu(null);
    if (term === null) {
      return;
    }
    switch (action) {
      case "copy":
        void copyText(term.getSelection()).then((ok) => {
          if (ok) {
            term.clearSelection();
          } else {
            showNote(t("termMenu.copyFailed"));
          }
        });
        break;
      case "paste":
        void readText().then((text) => {
          if (text === null) {
            showNote(t("termMenu.pasteBlocked"));
          } else {
            pasteText(text);
          }
        });
        break;
      case "selectAll":
        term.selectAll();
        break;
      case "clear":
        term.clear();
        time.reset();
        break;
      case "find":
        setSearchLines(bufferLines(term));
        setSearching(true);
        return;
    }
    term.focus();
  };

  // The menu bar calls the latest runMenu, so what it does never works from a stale render.
  const runMenuRef = useRef(runMenu);
  runMenuRef.current = runMenu;
  // Set by the banner while an AI action holds the connection, `null` otherwise.
  const takeoverRef = useRef<(() => void) | null>(null);
  const setTakeover = useCallback((take: (() => void) | null) => {
    takeoverRef.current = take;
  }, []);
  const onCommandsRef = useRef(onCommands);
  onCommandsRef.current = onCommands;
  useEffect(() => {
    onCommandsRef.current?.({
      copy: () => runMenuRef.current("copy"),
      paste: () => runMenuRef.current("paste"),
      find: () => runMenuRef.current("find"),
      ask: () => quoteKeysRef.current(true),
      send: () => quoteKeysRef.current(false),
      takeover: () => {
        const take = takeoverRef.current;
        take?.();
        return take !== null;
      },
    });
    return () => onCommandsRef.current?.(null);
  }, []);

  // The keys read the newest selection and callbacks, like the menu bar above.
  const quoteKeysRef = useRef<(ask: boolean) => boolean>(() => false);
  quoteKeysRef.current = (ask) => {
    if (bar.selection === null || onReference === undefined) {
      return false;
    }
    (ask ? quote.ask : quote.send)();
    return true;
  };

  const closeMenu = () => {
    setMenu(null);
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
    <div className="srx-term" ref={panelRef}>
      {pending !== null && (
        <PasteGuard text={pending} onConfirm={confirmPaste} onCancel={cancelPaste} />
      )}
      {searching && (
        <SearchBar
          lines={searchLines}
          onReveal={reveal}
          onClose={closeSearch}
          onSearchRecord={recording ? (text, options) => setRecordQuery({ text, options }) : undefined}
        />
      )}
      {recordQuery !== null && (
        <RecordViewer api={records} connectionId={connectionId} initialQuery={recordQuery.text}
          initialOptions={recordQuery.options}
          onClose={closeRecord} />
      )}
      <LeaseBanner
        connectionId={connectionId}
        api={lease}
        onTakeover={setTakeover}
      />
      <div className="srx-termrow">
        {timestampsOn && showTimes && (
          <TimeGutter
            rows={time.column.rows}
            firstLine={time.column.firstLine}
            stamps={time.column.stamps}
            rowHeightPx={time.column.rowHeightPx}
            zoneOffsetMinutes={-new Date().getTimezoneOffset()}
            hidden={time.column.alternate || time.column.rows === 0}
            gap={gutterGap(termRef.current, gapSlide?.px ?? null)}
          />
        )}
        {/* Where the focus is in the terminal, for the key bindings (DESIGN.md 4.19.1). */}
        <div
          ref={containerRef}
          data-testid="terminal"
          data-focus-scope="terminal"
          className="srx-term__screen"
        />
      </div>
      {failure !== null && (
        <div role="alert">
          {t("terminal.unavailable")}: {failure}
        </div>
      )}
      {bar.selection !== null && (
        <SelectionBar
          left={bar.selection.left}
          top={bar.selection.top}
          side={bar.selection.side}
          canAsk={onReference !== undefined}
          hint={bar.hint}
          onAsk={quote.ask}
          onSend={quote.send}
          onCopy={quote.copy}
        />
      )}
      {inline !== null && inlineHost !== null &&
        createPortal(
          <ExternalLinksProvider>
            <InlineChat card={inline.card} onClose={closeInline} session={inlineChat?.session(inline.card)} onFit={fitInline} />
          </ExternalLinksProvider>,
          inlineHost,
        )}
      {menu !== null && (
        <TerminalMenu x={menu.x} y={menu.y} canCopy={menu.canCopy} onAction={runMenu} onClose={closeMenu} />
      )}
      {note !== null && (
        <div role="status" className="srx-term__note">
          {note}
        </div>
      )}
    </div>
  );
}

/** What the time column needs to open the same gap as the rows: where, how tall, how far it slid. */
function gutterGap(term: Terminal | null, slidePx: number | null) {
  const gap = term === null || slidePx === null ? null : activeGap(term);
  return gap === null || slidePx === null ? undefined : { line: gap.line, rows: gap.rows, slidePx };
}

