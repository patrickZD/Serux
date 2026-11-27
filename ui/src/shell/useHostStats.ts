import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

/** One reading of this computer's load, as `src-tauri/src/host_stats.rs` sends it. A null is a load that cannot be read. */
export interface HostSample {
  cpuPercent: number | null;
  memoryPercent: number | null;
  gpuPercent: number | null;
}

export const HOST_POLL_MS = 2000;

async function readSample(): Promise<HostSample | null> {
  try {
    return await invoke<HostSample>("host_sample");
  } catch {
    // A failed reading only hides the group; the terminal and the rest of the bar go on (RL-06).
    return null;
  }
}

/**
 * The load of this computer for the status bar (DESIGN.md 3.1.15). Reads once, then every
 * 2 seconds while the window is visible. The value stays in this component's state only.
 */
export function useHostStats(): HostSample | null {
  const [sample, setSample] = useState<HostSample | null>(null);
  useEffect(() => {
    let alive = true;
    let timer: ReturnType<typeof setInterval> | undefined;
    const tick = () => {
      void readSample().then((next) => {
        if (alive) {
          setSample(next);
        }
      });
    };
    const stop = () => {
      if (timer !== undefined) {
        clearInterval(timer);
        timer = undefined;
      }
    };
    const start = () => {
      stop();
      tick();
      timer = setInterval(tick, HOST_POLL_MS);
    };
    const onVisibility = () => (document.visibilityState === "visible" ? start() : stop());
    if (document.visibilityState === "visible") {
      start();
    }
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      alive = false;
      stop();
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, []);
  return sample;
}
