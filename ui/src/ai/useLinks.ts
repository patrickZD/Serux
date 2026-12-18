import { useCallback, useEffect, useMemo, useState } from "react";

import type { AiApi, ConvKey } from "./api";
import type { LinkInfo } from "./useMention";

/** The most connections one chat may link besides its own; DESIGN.md 3.6, `<MAX_LINKED>`. */
export const MAX_LINKED = 4;

/** A tab that could be linked: an open serial or SSH connection of the window. */
export interface LinkCandidate {
  id: string;
  name: string;
}

/**
 * The `@` links of one chat (ADR-0069). The backend owns the set and writes the audit; this holds
 * a copy for the menu and reads it again after every change and when the chat changes. Without a
 * tab key (the general conversation) there is nothing to link to.
 */
export function useLinks(
  api: Pick<AiApi, "link" | "unlink" | "linked">,
  key: ConvKey,
  chat: number | null,
  candidates: readonly LinkCandidate[],
): LinkInfo | undefined {
  const [linked, setLinked] = useState<readonly string[]>([]);
  const ready = key !== null && chat !== null;
  const refresh = useCallback(async () => {
    if (key === null || chat === null) {
      return;
    }
    try {
      setLinked(await api.linked(key, chat));
    } catch {
      setLinked((prev) => (prev.length === 0 ? prev : []));
    }
  }, [api, key, chat]);
  useEffect(() => {
    // Another chat: forget the old set until the backend answers. `prev` stays when already empty,
    // so this never renders again by itself.
    setLinked((prev) => (prev.length === 0 ? prev : []));
    void refresh();
  }, [refresh]);
  const change = useCallback(
    async (run: (k: string, c: number) => Promise<void>) => {
      if (key === null || chat === null) {
        return false;
      }
      try {
        await run(key, chat);
        await refresh();
        return true;
      } catch {
        await refresh();
        return false;
      }
    },
    [key, chat, refresh],
  );
  return useMemo(
    () =>
      ready
        ? {
            candidates,
            // A link whose tab closed is gone in the backend as well; the menu shows live tabs only.
            linked: linked.filter((id) => candidates.some((c) => c.id === id)),
            max: MAX_LINKED,
            link: (id: string) => change((k, c) => api.link(k, c, id)),
            unlink: (id: string) => change((k, c) => api.unlink(k, c, id)),
          }
        : undefined,
    [ready, candidates, linked, change, api],
  );
}
