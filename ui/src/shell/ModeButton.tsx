import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { MODE_NAMES, type ModeName } from "../ai/modeApi";
import { Icon } from "../theme/Icon";

/**
 * The permission button of the toolstrip (figure 5, `ts-pmode`): `Permission <mode> v`. A click
 * opens a list of the three modes with the current one ticked, and picking one sets it for the
 * next action (DESIGN.md 3.7, 4.8.1). It is always on screen once a device is selected.
 */
export function ModeButton({ mode, onPick }: { mode: ModeName; onPick: (mode: ModeName) => void }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const ids = useId();

  useEffect(() => {
    if (!open) {
      return undefined;
    }
    const away = (e: MouseEvent) => {
      if (root.current !== null && !root.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape" && open) {
      setOpen(false);
      button.current?.focus();
    }
  };
  const name = t(`shell.mode.${mode}`);
  return (
    <div className="srx-menu srx-mode" ref={root} onKeyDown={onKeyDown}>
      <button
        ref={button}
        type="button"
        className={open ? "srx-mode__btn srx-mode__btn--open" : "srx-mode__btn"}
        data-mode={mode}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? `${ids}-list` : undefined}
        aria-label={t("shell.mode.button", { mode: name })}
        title={t("shell.mode.button", { mode: name })}
        onClick={() => setOpen((o) => !o)}
      >
        <span className="srx-mode__dot" aria-hidden="true" />
        <span>{t("shell.mode.label")}</span>
        <b>{name}</b>
        <Icon name="chevronDown" size={10} />
      </button>
      {open && (
        <div id={`${ids}-list`} role="menu" aria-label={t("shell.mode.label")} className="srx-menu__list">
          {MODE_NAMES.map((m) => (
            <button
              key={m}
              type="button"
              role="menuitemradio"
              aria-checked={m === mode}
              className="srx-menu__item"
              onClick={() => {
                setOpen(false);
                button.current?.focus();
                if (m !== mode) {
                  onPick(m);
                }
              }}
            >
              {/* The mockup's `.mk`: a slot every row has, so the names line up, with the tick in the current one. */}
              <span className="srx-menu__mk" aria-hidden="true">
                {m === mode && <Icon name="check" size={13} />}
              </span>
              {t(`shell.mode.${m}`)}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/**
 * The permission button in a tab with no device (a local terminal, the home page). It stays where
 * the real one is, greyed, so the setting does not seem to vanish (maintainer 2026-11-29). There is
 * no mode to show or set: the AI has no device to act on there (RL-20, RL-26).
 */
export function NoDeviceModeButton() {
  const { t } = useTranslation();
  return (
    <div className="srx-menu srx-mode">
      <button
        type="button"
        className="srx-mode__btn"
        disabled
        title={t("shell.mode.noDevice")}
        aria-label={t("shell.mode.button", { mode: t("shell.mode.none") })}
      >
        <span className="srx-mode__dot" aria-hidden="true" />
        <span>{t("shell.mode.label")}</span>
        <b>{t("shell.mode.none")}</b>
        <Icon name="chevronDown" size={10} />
      </button>
    </div>
  );
}
