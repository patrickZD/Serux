import { useEffect, useId, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";

import { terminalFontFamily } from "../terminal/font";
import { Select } from "../theme/Select";
import { FONT_FAMILY_MAX } from "./api";

/** Fonts offered in the list. Any other installed font can be typed in. */
export const FONT_CHOICES = [
  "MesloLGM Nerd Font",
  "Cascadia Mono",
  "Cascadia Code",
  "Consolas",
  "JetBrains Mono",
  "Fira Code",
  "Source Code Pro",
  "DejaVu Sans Mono",
  "Ubuntu Mono",
  "Courier New",
] as const;

const OTHER = "__other__";

/** Characters a font name may not have: they would end the CSS value it goes into. */
const BAD = /[;{}<>\\\u0000-\u001f\u007f]/;

export function validFontName(name: string): boolean {
  return name.length <= FONT_FAMILY_MAX && !BAD.test(name);
}

/**
 * Whether a font is installed, by drawing a test string in it with two different
 * fallbacks: a missing font falls back, so both widths equal the fallback's. The
 * browser has no list of installed fonts without asking for a permission, and
 * `document.fonts.check` answers true for any font that need not be downloaded.
 * `undefined` when it cannot tell (no canvas, as in tests).
 */
export function fontInstalled(name: string, doc: Document = document): boolean | undefined {
  const ctx = doc.createElement("canvas").getContext?.("2d");
  if (ctx === null || ctx === undefined) {
    return undefined;
  }
  const sample = "mmmmmmmmmwwwwwwwiiiIIl10O中文";
  const width = (family: string) => {
    ctx.font = `32px ${family}`;
    return ctx.measureText(sample).width;
  };
  return (["monospace", "serif", "sans-serif"] as const).some(
    (base) => width(`"${name}", ${base}`) !== width(base),
  );
}

/**
 * The terminal's font and size (DESIGN.md 4.13.1, 3.1.10). Shows a preview in the
 * chosen font, so the person sees what the terminal will look like before
 * closing the settings. A font that is not installed can still be chosen (the
 * file may be shared with another computer); it is marked, and the terminal uses
 * the next font of the list.
 */
export function TerminalFont({
  family,
  size,
  sizeMin,
  sizeMax,
  onFamily,
  onSize,
  installed = fontInstalled,
}: {
  family: string;
  size: number;
  sizeMin: number;
  sizeMax: number;
  onFamily: (family: string) => void;
  /** Resolves false when the size was not kept, so the slider goes back. */
  onSize: (size: number) => Promise<boolean> | void;
  installed?: (name: string) => boolean | undefined;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const listed = family === "" || (FONT_CHOICES as readonly string[]).includes(family);
  const [choice, setChoice] = useState(listed ? family : OTHER);
  const [typed, setTyped] = useState(listed ? "" : family);
  const [typedBad, setTypedBad] = useState(false);
  const [dragSize, setDragSize] = useState(String(size));

  useEffect(() => setDragSize(String(size)), [size]);
  useEffect(() => {
    const inList = family === "" || (FONT_CHOICES as readonly string[]).includes(family);
    setChoice(inList ? family : OTHER);
    if (!inList) {
      setTyped(family);
    }
  }, [family]);

  const present = useMemo(
    () => Object.fromEntries(FONT_CHOICES.map((f) => [f, installed(f)])) as Record<string, boolean | undefined>,
    [installed],
  );
  const current = choice === OTHER ? typed.trim() : choice;
  const missing = current !== "" && installed(current) === false;

  const pick = (value: string) => {
    setChoice(value);
    if (value !== OTHER) {
      onFamily(value);
    }
  };

  const saveTyped = () => {
    const name = typed.trim();
    if (!validFontName(name)) {
      setTypedBad(true);
      return;
    }
    setTypedBad(false);
    if (name !== family) {
      onFamily(name);
    }
  };

  const saveSize = () => {
    const value = Number(dragSize);
    if (value !== size) {
      // A save that fails leaves `size` as it was, so no effect puts the slider
      // back by itself: it is done here.
      void Promise.resolve(onSize(value)).then((kept) => {
        if (kept === false) {
          setDragSize(String(size));
        }
      });
    }
  };

  return (
    <>
      <div className="srx-set__grid">
        <label htmlFor={`${ids}-font`}>{t("settings.termFont")}</label>
        <Select id={`${ids}-font`} value={choice} onChange={(e) => pick(e.target.value)}>
          <option value="">{t("settings.termFontDefault")}</option>
          {FONT_CHOICES.map((f) => (
            <option key={f} value={f}>
              {present[f] === false ? t("settings.termFontNotInstalled", { name: f }) : f}
            </option>
          ))}
          <option value={OTHER}>{t("settings.termFontOther")}</option>
        </Select>

        {choice === OTHER && (
          <>
            <label htmlFor={`${ids}-typed`}>{t("settings.termFontName")}</label>
            <div>
              <input
                id={`${ids}-typed`}
                className="srx-set__path"
                value={typed}
                maxLength={FONT_FAMILY_MAX}
                aria-invalid={typedBad}
                onChange={(e) => setTyped(e.target.value)}
                onBlur={saveTyped}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    saveTyped();
                  }
                }}
              />
              {typedBad && <p className="srx-set__err">{t("settings.termFontInvalid")}</p>}
            </div>
          </>
        )}

        <label htmlFor={`${ids}-size`}>{t("settings.fontSize")}</label>
        <div className="srx-set__range">
          <input
            id={`${ids}-size`}
            type="range"
            min={sizeMin}
            max={sizeMax}
            step={1}
            value={dragSize}
            onChange={(e) => setDragSize(e.target.value)}
            onPointerUp={saveSize}
            onKeyUp={saveSize}
          />
          <span>{t("settings.fontValue", { size: dragSize })}</span>
        </div>
      </div>
      {missing && (
        <p className="srx-set__note" role="status">
          {t("settings.termFontMissing", { name: current })}
        </p>
      )}
      <div
        className="srx-set__preview"
        aria-label={t("settings.termPreview")}
        role="img"
        style={{ fontFamily: terminalFontFamily(current), fontSize: `${dragSize}px` }}
      >
        <div>
          <span className="srx-set__pv-green">{t("settings.pvUser")}</span>
          <span className="srx-set__pv-blue">{t("settings.pvPath")}</span>
          {t("settings.pvCommand")}
        </div>
        <div>{t("settings.pvOutput")}</div>
        <div>
          {t("settings.pvWide")} <span className="srx-set__pv-cursor"> </span>
        </div>
      </div>
    </>
  );
}
