import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { openTerminal, type TerminalConnection } from "./channel";
import { readTerminalTheme } from "./theme";

/**
 * One terminal wired to a backend session (T19, ADR-0013, DESIGN.md 4.15).
 * Received bytes go straight into the xterm instance and typed input goes
 * straight back, so terminal output never passes through React state.
 */
export function TerminalPanel({ connectionId }: { connectionId: string }) {
  const { t } = useTranslation();
  const containerRef = useRef<HTMLDivElement>(null);
  // Only the failure text is state. It is a message about the connection, not
  // terminal output.
  const [failure, setFailure] = useState<string | null>(null);

  useEffect(() => {
    const container = containerRef.current;
    if (container === null) {
      return;
    }
    const term = new Terminal({ cursorBlink: true, theme: readTerminalTheme() });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(container);
    fit.fit();
    term.focus();

    let disposed = false;
    let connection: TerminalConnection | null = null;
    const encoder = new TextEncoder();

    // Nothing is sent before the session is open. Input typed in that short
    // window is dropped, because the device cannot receive it yet either.
    const dataListener = term.onData((text) => {
      void connection?.input(encoder.encode(text));
    });
    const resizeListener = term.onResize(({ rows, cols }) => {
      void connection?.resize(rows, cols);
    });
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

    openTerminal(connectionId, (bytes) => term.write(bytes))
      .then((opened) => {
        if (disposed) {
          // The panel went away while the session was opening. Close it, or
          // the backend would keep a session nobody can see.
          void opened.close();
          return;
        }
        connection = opened;
        void opened.resize(term.rows, term.cols);
      })
      .catch((reason: unknown) => {
        if (!disposed) {
          setFailure(reason instanceof Error ? reason.message : String(reason));
        }
      });

    return () => {
      disposed = true;
      window.removeEventListener("resize", onWindowResize);
      observer.disconnect();
      dataListener.dispose();
      resizeListener.dispose();
      void connection?.close();
      term.dispose();
    };
  }, [connectionId]);

  return (
    <div style={{ height: "100%", position: "relative" }}>
      <div ref={containerRef} data-testid="terminal" style={{ height: "100%" }} />
      {failure !== null && (
        <div role="alert">
          {t("terminal.unavailable")}: {failure}
        </div>
      )}
    </div>
  );
}
