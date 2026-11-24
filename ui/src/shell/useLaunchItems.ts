import { useCallback, useEffect, useState } from "react";

import { listLaunchItems, type LaunchItemView } from "./localShell";

/**
 * The shells this computer can start, for every entry that opens a local
 * terminal (DESIGN.md 4.17.1). Asked once at the start and again on `refresh`,
 * which the new-session dialog calls when it opens, so a shell or a WSL
 * distribution installed meanwhile is found. Looking starts no process.
 *
 * The first list is empty until the answer comes; the entries stay disabled for
 * that moment, which is short because the backend only reads the path and the
 * registry.
 */
export function useLaunchItems(): {
  items: readonly LaunchItemView[];
  refresh: () => Promise<readonly LaunchItemView[]>;
} {
  const [items, setItems] = useState<readonly LaunchItemView[]>([]);

  const refresh = useCallback(async () => {
    const found = await listLaunchItems();
    setItems(found);
    return found;
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  return { items, refresh };
}
