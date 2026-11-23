import { useCallback, useEffect, useRef, useState } from "react";

import { shouldShowWhatsNew, whatsNewFor } from "./whatsNewContent";

/**
 * When the what's-new carousel is open (DESIGN.md 3.1.13). It opens by itself
 * once, when the version has pages, was not seen and the first-run questions are
 * done. Closing for any reason, by finishing, skipping or the close button,
 * records the version through `save`. A failed record only means it shows again
 * next start, so the window closes anyway. `show` opens it on request.
 */
export function useWhatsNew({
  version,
  seen,
  ready,
  save,
}: {
  version: string;
  /** The version recorded in the settings file, `null` when none. */
  seen: string | null | undefined;
  /** False until the settings are read and language and theme are chosen. */
  ready: boolean;
  save: (version: string) => Promise<unknown>;
}) {
  const [open, setOpen] = useState(false);
  // Decided once per run, so closing it never lets the rule open it again.
  const decided = useRef(false);
  const saveRef = useRef(save);
  saveRef.current = save;

  useEffect(() => {
    if (!ready || decided.current) {
      return;
    }
    decided.current = true;
    if (shouldShowWhatsNew(version, seen)) {
      setOpen(true);
    }
  }, [ready, version, seen]);

  const close = useCallback(() => {
    setOpen(false);
    saveRef.current(version).catch(() => {
      // Not recorded: it shows again at the next start, which is harmless.
    });
  }, [version]);

  const show = useCallback(() => {
    if (whatsNewFor(version) !== undefined) {
      setOpen(true);
    }
  }, [version]);

  return { open, close, show };
}
