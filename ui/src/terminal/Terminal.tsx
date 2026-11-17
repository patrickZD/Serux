import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { useEffect, useRef } from "react";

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
    const term = new Terminal({ cursorBlink: true });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(container);
    fit.fit();
    term.focus();
    return () => {
      term.dispose();
    };
  }, []);

  return <div ref={containerRef} data-testid="terminal" style={{ height: "100%" }} />;
}
