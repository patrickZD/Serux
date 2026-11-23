import type { ViewChoice } from "../terminal/ViewSwitch";
import type { ViewPrefs } from "../terminal/viewPrefs";

/**
 * The ticks of the View menu for one connection. The encoding is ticked only in text
 * view: HEX shows bytes, and a tick on an encoding would claim it is being used.
 */
export function viewMenuChecked(prefs: ViewPrefs): Record<string, boolean> {
  const text = prefs.view.mode === "text";
  return {
    "view.text": text,
    "view.hex": !text,
    "view.utf8": text && prefs.view.charset === "utf8",
    "view.gbk": text && prefs.view.charset === "gbk",
    "view.timestamps": prefs.showTimes,
  };
}

/** What the View menu items do to one connection's display choices. */
export function viewMenuActions(
  prefs: ViewPrefs,
  setView: (view: ViewChoice) => void,
  setShowTimes: (on: boolean) => void,
): Record<string, () => void> {
  const charset = prefs.view.charset;
  return {
    "view.text": () => setView({ mode: "text", charset }),
    "view.hex": () => setView({ mode: "hex", charset }),
    "view.utf8": () => setView({ mode: "text", charset: "utf8" }),
    "view.gbk": () => setView({ mode: "text", charset: "gbk" }),
    "view.timestamps": () => setShowTimes(!prefs.showTimes),
  };
}
