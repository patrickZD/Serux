import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { useEffect, useRef } from "react";

import { readTerminalTheme } from "./theme";

/**
 * Hosts one xterm.js instance. The xterm object lives outside React state:
 * terminal bytes are written to it directly and never rendered by React
 * (ADR-0013, DESIGN.md 4.15).
 */
export function TerminalView() {
  const containerRef = useRef<HTMLDivElement>(null);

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

    // Repaint when the theme switches between dark and light (ADR-0019).
    const observer = new MutationObserver(() => {
      term.options.theme = readTerminalTheme();
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });

    return () => {
      observer.disconnect();
      term.dispose();
    };
  }, []);

  return <div ref={containerRef} data-testid="terminal" style={{ height: "100%" }} />;
}
