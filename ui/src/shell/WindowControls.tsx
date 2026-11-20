import "./shell.css";

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import type { WindowApi } from "./windowApi";

const MIN = "M3 8h10";
const MAX = "M3.5 3.5h9v9h-9z";
const RESTORE = "M5.5 3.5h7v7M3.5 5.5h7v7h-7z";
const CLOSE = "M3.5 3.5l9 9M12.5 3.5l-9 9";

function Glyph({ d }: { d: string }) {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.2" aria-hidden="true">
      <path d={d} />
    </svg>
  );
}

/**
 * Minimize, maximize or restore, and close, at the right edge of the title bar.
 * Whether the window is maximized is read from the window and re-read whenever
 * it is resized, so a maximize done by a double click or the system is shown
 * too; it is not kept as a separate truth here. If the window cannot be asked,
 * the button stays on Maximize and still works.
 */
export function WindowControls({ api }: { api: WindowApi }) {
  const { t } = useTranslation();
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    let alive = true;
    let stop: (() => void) | null = null;
    const read = () => {
      api
        .isMaximized()
        .then((m) => alive && setMaximized(m))
        .catch(() => {});
    };
    read();
    api
      .onResized(read)
      .then((unlisten) => {
        if (alive) {
          stop = unlisten;
        } else {
          unlisten();
        }
      })
      .catch(() => {});
    return () => {
      alive = false;
      stop?.();
    };
  }, [api]);

  const run = (call: () => Promise<void>) => () => {
    call().catch(() => {});
  };

  return (
    <div className="srx-winctl" data-part="window">
      <button type="button" className="srx-winbtn" aria-label={t("titlebar.minimize")} onClick={run(api.minimize)}>
        <Glyph d={MIN} />
      </button>
      <button
        type="button"
        className="srx-winbtn"
        aria-label={maximized ? t("titlebar.restore") : t("titlebar.maximize")}
        onClick={run(api.toggleMaximize)}
      >
        <Glyph d={maximized ? RESTORE : MAX} />
      </button>
      <button type="button" className="srx-winbtn srx-winbtn--close" aria-label={t("titlebar.close")} onClick={run(api.close)}>
        <Glyph d={CLOSE} />
      </button>
    </div>
  );
}
