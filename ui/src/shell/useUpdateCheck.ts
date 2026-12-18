import { useCallback, useEffect, useRef, useState } from "react";

import type { UpdateApi, UpdateInfo, UpdateProgress } from "./updateApi";

/** What the title-bar update chip shows (DESIGN.md 4.18.3, ADR-0073 D6). */
export type UpdatePhase =
  | { kind: "offer"; info: UpdateInfo }
  | { kind: "downloading"; info: UpdateInfo; progress: UpdateProgress }
  | { kind: "ready"; info: UpdateInfo };

export interface UpdateController {
  phase: UpdatePhase | null;
  /** The manual check found this version: show the offer chip. */
  show: (info: UpdateInfo) => void;
  /** Start the background download of the offered version. */
  download: () => void;
  /** Skip only this version and hide the chip. */
  skip: () => void;
  /** Install the downloaded version now and restart. */
  restartNow: () => Promise<void>;
}

/**
 * The start-up update check and the chip it drives. The check runs once when
 * `ready` turns true and is silent on failure (ADR-0073 D7). The chip does not
 * interrupt a running session, so nothing waits for `busy` (D8). Download and
 * signature results arrive by event: progress, ready, or back to the offer.
 */
export function useUpdateCheck({ api, ready }: { api: UpdateApi; ready: boolean }): UpdateController {
  const [phase, setPhase] = useState<UpdatePhase | null>(null);
  const started = useRef(false);

  useEffect(() => {
    if (!ready || started.current) {
      return;
    }
    started.current = true;
    api
      .checkStartup()
      .then((info) => {
        if (info) {
          setPhase({ kind: "offer", info });
        }
      })
      .catch(() => {
        // Silent: the check never shows an error (ADR-0073 D7).
      });
  }, [api, ready]);

  useEffect(() => {
    let live = true;
    const offs: (() => void)[] = [];
    const keep = (off: () => void) => {
      if (live) {
        offs.push(off);
      } else {
        off();
      }
    };
    // A window without the event bridge (tests, a plain browser) simply gets no events.
    const silent = () => {};
    void api
      .onProgress((progress) => {
        if (live) {
          setPhase((p) => (p?.kind === "downloading" ? { ...p, progress } : p));
        }
      })
      .then(keep, silent);
    void api
      .onReady((info) => {
        if (live) {
          setPhase({ kind: "ready", info });
        }
      })
      .then(keep, silent);
    void api
      .onFailed(() => {
        if (live) {
          setPhase((p) => (p?.kind === "downloading" ? { kind: "offer", info: p.info } : p));
        }
      })
      .then(keep, silent);
    return () => {
      live = false;
      for (const off of offs) {
        off();
      }
    };
  }, [api]);

  const show = useCallback((info: UpdateInfo) => setPhase({ kind: "offer", info }), []);

  const download = useCallback(() => {
    setPhase((p) => {
      if (p?.kind !== "offer") {
        return p;
      }
      const info = p.info;
      void api.download().catch(() => {
        // Refused before downloading (for example the download host is not allowed):
        // stay on the offer, like a failed check.
        setPhase((cur) => (cur?.kind === "downloading" ? { kind: "offer", info: cur.info } : cur));
      });
      return { kind: "downloading", info, progress: { downloaded: 0, total: null } };
    });
  }, [api]);

  const skip = useCallback(() => {
    setPhase((p) => {
      if (p === null) {
        return p;
      }
      void api.skip(p.info.version).catch(() => {
        // The chip hides either way; the next start offers it again.
      });
      return null;
    });
  }, [api]);

  const restartNow = useCallback(async () => {
    try {
      await api.install();
    } catch {
      // The installer did not start; the chip stays ready so it can be tried again.
    }
  }, [api]);

  return { phase, show, download, skip, restartNow };
}
