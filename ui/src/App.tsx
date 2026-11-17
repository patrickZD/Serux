import { useState } from "react";
import { useTranslation } from "react-i18next";

import { DevicePanel } from "./device/DevicePanel";
import { needsLanguageChoice } from "./i18n";
import { LanguagePrompt } from "./i18n/LanguagePrompt";
import { RecoveryNotice } from "./shell/RecoveryNotice";
import { TerminalPanel } from "./terminal/TerminalPanel";
import { ThemePrompt } from "./theme/ThemePrompt";
import { needsThemeChoice, useTheme } from "./theme/useTheme";

export function App() {
  const { t } = useTranslation();
  const [devicesOpen, setDevicesOpen] = useState(false);
  const [languageOpen, setLanguageOpen] = useState(needsLanguageChoice);
  const [themeOpen, setThemeOpen] = useState(needsThemeChoice);
  // Applies the stored theme, or dark on a fresh install, before first paint.
  useTheme();

  if (languageOpen) {
    return <LanguagePrompt onDone={() => setLanguageOpen(false)} />;
  }
  if (themeOpen) {
    return <ThemePrompt onDone={() => setThemeOpen(false)} />;
  }
  // v0.1 shows the demo connection until real device sessions arrive (T35).
  return (
    <>
      <RecoveryNotice />
      <div>
        <button type="button" onClick={() => setDevicesOpen(true)}>
          {t("app.devices")}
        </button>
      </div>
      {/* The terminal stays mounted under the panel, so opening the device list
          does not close and reopen its session. */}
      <div hidden={devicesOpen} style={{ height: "100%" }}>
        <TerminalPanel connectionId="com:demo" />
      </div>
      {devicesOpen && (
        <div>
          <button type="button" onClick={() => setDevicesOpen(false)}>
            {t("app.close")}
          </button>
          <DevicePanel />
        </div>
      )}
    </>
  );
}
