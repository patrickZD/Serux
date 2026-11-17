// Dev-only xterm.js throughput benchmark (T9, AC-56). Opened with `#bench` in
// `npm run tauri dev`. Bytes come from the Rust `bench_stream` command over a
// Tauri channel, the same path real terminal bytes will use (DESIGN.md 4.14).
import { Channel, invoke } from "@tauri-apps/api/core";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";

import { percentile, summarizeFrames, type FrameSummary } from "./metrics";

export interface BenchOptions {
  bytesPerSec: number;
  flushMs: number;
  seconds: number;
}

export interface BenchResult extends FrameSummary {
  flushMs: number;
  bytesPerSec: number;
  bytesSent: number;
  bytesReceived: number;
  // Time from term.write() to its completion callback, sampled every 250 ms.
  // The callback fires after xterm has parsed everything queued before it, so
  // this is the delay a typed echo would see behind the stream.
  echoP50Ms: number;
  echoP95Ms: number;
  echoMaxMs: number;
  heapIdleMb: number;
  heapEndMb: number;
}

function heapMb(): number {
  const mem = (performance as Performance & { memory?: { usedJSHeapSize: number } }).memory;
  return mem === undefined ? -1 : mem.usedJSHeapSize / 1048576;
}

function sampleFrames(stamps: number[], stop: () => boolean): void {
  const tick = (t: number): void => {
    stamps.push(t);
    if (!stop()) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

function sampleEcho(term: Terminal, out: number[], stop: () => boolean): void {
  const timer = window.setInterval(() => {
    if (stop()) {
      window.clearInterval(timer);
      return;
    }
    const t0 = performance.now();
    term.write("\x1b[0m", () => out.push(performance.now() - t0));
  }, 250);
}

export async function runThroughput(host: HTMLElement, opts: BenchOptions): Promise<BenchResult> {
  const term = new Terminal({ scrollback: 1000 });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.open(host);
  fit.fit();

  const stamps: number[] = [];
  const echoes: number[] = [];
  let done = false;
  let received = 0;
  const heapIdleMb = heapMb();

  const channel = new Channel<ArrayBuffer>();
  channel.onmessage = (data) => {
    received += data.byteLength;
    term.write(new Uint8Array(data));
  };

  sampleFrames(stamps, () => done);
  sampleEcho(term, echoes, () => done);
  const bytesSent = await invoke<number>("bench_stream", {
    bytesPerSec: opts.bytesPerSec,
    flushMs: opts.flushMs,
    seconds: opts.seconds,
    onData: channel,
  });
  // Let xterm drain what is still queued before reading the end state.
  await new Promise<void>((resolve) => term.write("", resolve));
  done = true;
  const heapEndMb = heapMb();
  term.dispose();

  return {
    ...summarizeFrames(stamps),
    flushMs: opts.flushMs,
    bytesPerSec: opts.bytesPerSec,
    bytesSent,
    bytesReceived: received,
    echoP50Ms: percentile(echoes, 50),
    echoP95Ms: percentile(echoes, 95),
    echoMaxMs: Math.max(0, ...echoes),
    heapIdleMb,
    heapEndMb,
  };
}
