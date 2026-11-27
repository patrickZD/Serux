import { useCallback, useEffect, useState } from "react";

import type { ModeApi, ModeName } from "./modeApi";

/**
 * The permission mode of `device` for its next action (DESIGN.md 4.8.1). The backend keeps it; this
 * reads it again when the device changes, when the backend says it changed on its own (a reconnect
 * ended `auto`, a new conversation went back to the default) and after a pick. `null` while there is
 * no device or the first read is out.
 */
export function useMode(
  api: ModeApi,
  device: string | null,
): { mode: ModeName | null; choose: (mode: ModeName) => void } {
  const [shown, setShown] = useState<{ device: string; mode: ModeName } | null>(null);

  useEffect(() => {
    if (device === null) {
      return undefined;
    }
    let live = true;
    const read = () => {
      void api
        .get(device)
        .then((mode) => live && setShown({ device, mode }))
        .catch(() => undefined);
    };
    read();
    let unlisten: (() => void) | null = null;
    void api
      .onChanged(read)
      .then((off) => {
        if (live) {
          unlisten = off;
        } else {
          off();
        }
      })
      .catch(() => undefined);
    return () => {
      live = false;
      unlisten?.();
    };
  }, [api, device]);

  const choose = useCallback(
    (mode: ModeName) => {
      if (device === null) {
        return;
      }
      // The mode shown changes only when the backend says it did: a change that could not be
      // recorded leaves the old one on screen.
      void api
        .set(device, mode)
        .then((done) => setShown({ device, mode: done }))
        .catch(() => undefined);
    },
    [api, device],
  );

  return { mode: device !== null && shown?.device === device ? shown.mode : null, choose };
}
