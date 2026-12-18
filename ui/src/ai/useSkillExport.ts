// Export state shared by the drawer and the `/skills` list (T195, DESIGN.md 4.9.7,
// ADR-0074 D20 to D24): target menu, folder pick, overwrite confirm and result.
import { useCallback, useState } from "react";

import { asSkillError, type AiApi, type ConvKey, type SkillExportTarget } from "./api";

/** An export waiting for the person's yes to overwrite `<name>/SKILL.md` in the target. */
export interface ExportConfirm {
  name: string;
  target: SkillExportTarget;
  /** The one-time folder token, when the target is a picked folder. */
  token: string | null;
}

/** A finished export: name, target and how many files were copied. */
export interface ExportDone {
  name: string;
  target: SkillExportTarget;
  files: number;
}

export interface SkillExportState {
  menuOpen: boolean;
  busy: boolean;
  confirm: ExportConfirm | null;
  /** A failure kind from the backend, or `null`. */
  error: string | null;
  done: ExportDone | null;
  openMenu: () => void;
  closeMenu: () => void;
  pick: (name: string, target: SkillExportTarget) => Promise<void>;
  confirmReplace: () => Promise<void>;
  cancelConfirm: () => void;
  reset: () => void;
}

/** Picks a target, asks the folder when needed, exports and asks before replacing. */
export function useSkillExport(api: AiApi, key: ConvKey): SkillExportState {
  const [menuOpen, setMenuOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<ExportConfirm | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<ExportDone | null>(null);

  const run = useCallback(
    async (name: string, target: SkillExportTarget, token: string | null, replace: boolean) => {
      setBusy(true);
      setError(null);
      try {
        const reply = await api.skillExport(key, name, target, token, replace);
        setConfirm(null);
        setDone({ name: reply.name, target: reply.target, files: reply.files });
      } catch (reason) {
        const err = asSkillError(reason);
        if (err.kind === "needs_confirm") {
          setConfirm({ name, target, token });
        } else {
          setError(err.kind);
        }
      } finally {
        setBusy(false);
      }
    },
    [api, key],
  );

  const pick = useCallback(
    async (name: string, target: SkillExportTarget) => {
      setMenuOpen(false);
      setDone(null);
      setError(null);
      let token: string | null = null;
      if (target === "folder") {
        try {
          token = await api.skillExportPickFolder();
        } catch (reason) {
          setError(asSkillError(reason).kind);
          return;
        }
        if (token === null) {
          return;
        }
      }
      await run(name, target, token, false);
    },
    [api, run],
  );

  const confirmReplace = useCallback(async () => {
    if (confirm !== null) {
      await run(confirm.name, confirm.target, confirm.token, true);
    }
  }, [confirm, run]);

  const reset = useCallback(() => {
    setMenuOpen(false);
    setConfirm(null);
    setError(null);
    setDone(null);
  }, []);

  return {
    menuOpen,
    busy,
    confirm,
    error,
    done,
    openMenu: () => setMenuOpen(true),
    closeMenu: () => setMenuOpen(false),
    pick,
    confirmReplace,
    cancelConfirm: () => setConfirm(null),
    reset,
  };
}
