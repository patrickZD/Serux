import "../theme/dialog.css";
import "./newSession.css";

import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon, type IconName } from "../theme/Icon";
import { useDraggable } from "../theme/useDraggable";

export type NewSessionKind = "serial" | "ssh";

// The local terminal is not listed until it exists (ROADMAP v0.2.5).
const CHOICES: ReadonlyArray<{ kind: NewSessionKind; icon: IconName }> = [
  { kind: "serial", icon: "serial" },
  { kind: "ssh", icon: "ssh" },
];

// What was picked last, kept for the life of the window only (DESIGN.md 3.1.17).
let lastKind: NewSessionKind = "serial";

/** Forget the last choice. Tests use it; the app never does. */
export function resetNewSessionMemory(): void {
  lastKind = "serial";
}

/**
 * The window that asks what kind of session to make (DESIGN.md 3.1.17): two
 * large cards, serial and SSH. The focus starts on the card used last time.
 * Left, right and Tab move between the cards, Enter or Space picks the focused
 * one, 1 and 2 pick directly, Escape closes. The caller gives the focus back to
 * the control that opened it. Pressing the backdrop does nothing, like the
 * other dialogs.
 */
export function NewSessionDialog({
  onPick,
  onClose,
}: {
  onPick: (kind: NewSessionKind) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const cards = useRef<Array<HTMLButtonElement | null>>([]);
  const [initial] = useState(() => Math.max(0, CHOICES.findIndex((c) => c.kind === lastKind)));

  useEffect(() => {
    cards.current[initial]?.focus();
  }, [initial]);

  const pick = (kind: NewSessionKind) => {
    lastKind = kind;
    onPick(kind);
  };

  const step = (from: number, by: 1 | -1) => cards.current[(from + by + CHOICES.length) % CHOICES.length]?.focus();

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
          {CHOICES.map((choice, i) => (
            <button
              key={choice.kind}
              ref={(el) => {
                cards.current[i] = el;
              }}
              type="button"
              className="srx-newdlg__card"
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
              <span className="srx-newdlg__desc">{t(`shell.newSessionDesc.${choice.kind}`)}</span>
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
