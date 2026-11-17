// Dev-only page for T9. Reached with `#bench`; never bundled into release.
import { invoke } from "@tauri-apps/api/core";

import { runThroughput, type BenchResult } from "./throughput";

const RATE = 2_000_000;
const SECONDS = 60;

export async function mountBench(root: HTMLElement): Promise<void> {
  const out = document.createElement("pre");
  const host = document.createElement("div");
  host.style.height = "60vh";
  root.replaceChildren(out, host);

  const results: BenchResult[] = [];
  for (const flushMs of [16, 50]) {
    out.textContent = `running flushMs=${flushMs} for ${SECONDS}s ...\n${JSON.stringify(results, null, 2)}`;
    results.push(await runThroughput(host, { bytesPerSec: RATE, flushMs, seconds: SECONDS }));
  }
  out.textContent = `done\n${JSON.stringify(results, null, 2)}`;
  await invoke("bench_report", { json: JSON.stringify(results) });
}
