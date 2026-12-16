import "../theme/dialog.css";
import "./newSession.css";

import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { asOpenFailure } from "../serial/api";
import { Icon, type IconName } from "../theme/Icon";
import { useDraggable } from "../theme/useDraggable";
import { localFailureWords, type LaunchItemView } from "./localShell";

/** The kinds the caller opens a dialog for. A local terminal opens by shell, not by kind. */
export type NewSessionKind = "serial" | "ssh";

type CardKind = NewSessionKind | "local";

const CHOICES: ReadonlyArray<{ kind: CardKind; icon: IconName }> = [
  { kind: "serial", icon: "serial" },
  { kind: "ssh", icon: "ssh" },
  { kind: "local", icon: "terminal" },
];

// What was picked last, kept for the life of the window only (DESIGN.md 3.1.17).
let lastKind: CardKind = "serial";

/** Forget the last choice. Tests use it; the app never does. */
export function resetNewSessionMemory(): void {
  lastKind = "serial";
}

/** The shells of this computer, one button each. Picking one opens it. */
function ShellList({
  items,
  busy,
  failure,
  onOpen,
  firstRef,
}: {
  items: readonly LaunchItemView[];
  busy: boolean;
  failure: string | null;
  onOpen: (id: string) => void;
  firstRef: React.RefObject<HTMLButtonElement | null>;
}) {
  const { t } = useTranslation();
  const buttons = useRef<Array<HTMLButtonElement | null>>([]);
  const step = (from: number, by: 1 | -1) => buttons.current[(from + by + items.length) % items.length]?.focus();
  return (
    <div className="srx-newdlg__shells">
      <ul aria-label={t("shell.localList")} className="srx-newdlg__list">
        {items.map((item, i) => (
          <li key={item.id}>
            <button
              type="button"
              className="srx-newdlg__shell"
              disabled={busy}
              ref={(el) => {
                buttons.current[i] = el;
                if (i === 0) {
                  firstRef.current = el;
                }
              }}
              onClick={() => onOpen(item.id)}
              onKeyDown={(e) => {
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  step(i, 1);
                } else if (e.key === "ArrowUp") {
                  e.preventDefault();
                  step(i, -1);
                }
              }}
            >
              <Icon name="terminal" size={14} />
              {item.label}
            </button>
          </li>
        ))}
      </ul>
      {failure !== null && <p role="alert">{failure}</p>}
    </div>
  );
}

/**
 * The window that asks what kind of session to make (DESIGN.md 3.1.17): three
 * large cards, serial, SSH and local terminal. The focus starts on the card used
 * last time. Left, right and Tab move between the cards, Enter or Space picks the
 * focused one, 1, 2 and 3 pick directly, Escape closes.
 *
 * Serial and SSH are handed to the caller, which opens their own dialog. The
 * local card opens a list of the shells of this computer in this window; one
 * pick opens that shell, and a shell that will not start is explained here, so
 * the person can try another. With no shell found the card is disabled and says
 * so. The caller gives the focus back to the control that opened it. Pressing the
 * backdrop does nothing, like the other dialogs.
 */
export function NewSessionDialog({
  localItems,
  onPick,
  onOpenLocal,
  onClose,
  startWithLocal = false,
}: {
  localItems: readonly LaunchItemView[];
  /** Open with the list of shells already showing: the entry that is about a local terminal. */
  startWithLocal?: boolean;
  onPick: (kind: NewSessionKind) => void;
  /** Open the shell `id`. A rejection is shown here; success is the caller's to close on. */
  onOpenLocal: (id: string) => Promise<void>;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const cards = useRef<Array<HTMLButtonElement | null>>([]);
  const firstShell = useRef<HTMLButtonElement | null>(null);
  const noShell = localItems.length === 0;
  const [initial] = useState(() =>
    startWithLocal && !noShell
      ? CHOICES.findIndex((c) => c.kind === "local")
      : Math.max(0, CHOICES.findIndex((c) => c.kind === lastKind && !(c.kind === "local" && noShell))),
  );
  const [listing, setListing] = useState(startWithLocal && !noShell);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  useEffect(() => {
    cards.current[initial]?.focus();
  }, [initial]);

  useEffect(() => {
    if (listing) {
      firstShell.current?.focus();
    }
  }, [listing]);

  const pick = (kind: CardKind) => {
    if (kind === "local") {
      if (!noShell) {
        lastKind = "local";
        setFailure(null);
        setListing(true);
      }
      return;
    }
    lastKind = kind;
    onPick(kind);
  };

  const open = (id: string) => {
    if (busy) {
      return;
    }
    setBusy(true);
    setFailure(null);
    onOpenLocal(id)
      .catch((reason) => setFailure(localFailureWords(asOpenFailure(reason).kind, t)))
      .finally(() => setBusy(false));
  };

  const step = (from: number, by: 1 | -1) => {
    // The next enabled card in that direction, wrapping round; a disabled one is skipped.
    for (let n = 1; n <= CHOICES.length; n += 1) {
      const at = (((from + by * n) % CHOICES.length) + CHOICES.length) % CHOICES.length;
      const card = cards.current[at];
      if (card !== null && card !== undefined && !card.disabled) {
        card.focus();
        return;
      }
    }
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      onClose();
      return;
    }
    // A digit is a shortcut only on its own: Ctrl+1 and the like are not ours.
    if (e.ctrlKey || e.altKey || e.metaKey) {
      return;
    }
    const choice = /^[1-9]$/.test(e.key) ? CHOICES[Number(e.key) - 1] : undefined;
    if (choice !== undefined) {
      e.preventDefault();
      pick(choice.kind);
    }
  };

  return (
    <div className="srx-dialog-backdrop srx-newdlg__backdrop">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        className="srx-nf srx-nf--narrow srx-newdlg"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={onKeyDown}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <Icon name="newSession" size={16} />
          <h2 id={`${ids}-title`}>{t("shell.newSession")}</h2>
          <button type="button" className="srx-nf__x" aria-label={t("shell.newSessionClose")} onClick={onClose}>
            <Icon name="close" size={14} />
          </button>
        </div>
        <div className="srx-nf__bd srx-newdlg__bd">
          {CHOICES.map((choice, i) => {
            const unavailable = choice.kind === "local" && noShell;
            return (
              <button
                key={choice.kind}
                ref={(el) => {
                  cards.current[i] = el;
                }}
                type="button"
                className="srx-newdlg__card"
                disabled={unavailable}
                aria-expanded={choice.kind === "local" ? listing : undefined}
                onClick={() => pick(choice.kind)}
                onKeyDown={(e) => {
                  if (e.key === "ArrowRight") {
                    e.preventDefault();
                    step(i, 1);
                  } else if (e.key === "ArrowLeft") {
                    e.preventDefault();
                    step(i, -1);
                  }
                }}
              >
                <Icon name={choice.icon} size={28} />
                <span className="srx-newdlg__name">{t(`shell.newSessionKind.${choice.kind}`)}</span>
                <span className="srx-newdlg__desc">
                  {unavailable ? t("shell.localNone") : t(`shell.newSessionDesc.${choice.kind}`)}
                </span>
              </button>
            );
          })}
        </div>
        {listing && (
          <ShellList items={localItems} busy={busy} failure={failure} onOpen={open} firstRef={firstShell} />
        )}
      </div>
    </div>
  );
}
