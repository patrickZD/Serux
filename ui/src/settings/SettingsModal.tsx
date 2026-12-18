import "./settings.css";

import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { Binding } from "../keys/api";
import { Icon } from "../theme/Icon";
import { Select } from "../theme/Select";
import { SessionsPath } from "./SessionsPath";
import { Endpoints } from "./Endpoints";
import { Rules } from "./Rules";
import { Search } from "./Search";
import { Shortcuts } from "./Shortcuts";
import { Storage } from "./Storage";
import { TerminalFont } from "./TerminalFont";
import { Updates } from "./Updates";
import type { EndpointsApi } from "./endpointsApi";
import type { RulesApi } from "./rulesApi";
import type { SearchApi } from "./searchApi";
import type { UpdateApi, UpdateInfo } from "../shell/updateApi";
import type { CleanedView, UsageView } from "./storageApi";
import {
  asSettingsError,
  FONT_SIZE_MAX,
  FONT_SIZE_MIN,
  RETENTIONS,
  SCROLLBACK_MAX,
  SCROLLBACK_MIN,
  type Settings,
  type SettingsLanguage,
  type SettingsTheme,
} from "./api";
import { useDraggable } from "../theme/useDraggable";

// The order and groups of mockup figure 6. A group appears only when it has a
// section, so the later ones (Skill, Hook, MCP, updates) are not reserved.
const GROUPS = [
  { id: "general", sections: ["appearance", "storage", "terminal", "keys"] },
  { id: "ai", sections: ["endpoints", "search", "rules"] },
  { id: "system", sections: ["updates"] },
] as const;
type Section = (typeof GROUPS)[number]["sections"][number];

/** A whole number inside the accepted range, or null. Rejects "12.5", "-1", "1e4", "". */
export function parseScrollback(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d+$/.test(trimmed)) {
    return null;
  }
  const value = Number(trimmed);
  return value >= SCROLLBACK_MIN && value <= SCROLLBACK_MAX ? value : null;
}

/**
 * The settings window (DESIGN.md 4.13.1, mockup figure 6). A change is saved as
 * soon as it is made, except the two that are typed or dragged, which are saved
 * when the person lets go. If a save fails the control goes back to the saved
 * value and the reason is shown: the panel never shows a setting that was not kept.
 *
 * v0.2 has five sections. The Skill, Hook, MCP and update sections of the mockup
 * do not exist yet and are not listed.
 */
export function SettingsModal({
  settings,
  problem,
  sessionsPath,
  sessionsDir,
  keymap,
  availableCommands,
  storage,
  endpoints,
  search,
  rules,
  updates,
  initialSection,
  onChange,
  onClose,
}: {
  settings: Settings;
  /** The key bindings and what the shortcuts section can do with them. */
  keymap: {
    bindings: readonly Binding[];
    problem: string | null;
    save: (command: string, keys: string) => Promise<void>;
    reset: () => Promise<void>;
    pause: (on: boolean) => void;
  };
  /** The commands that have something to run today. */
  availableCommands: ReadonlySet<string>;
  /** What the records take and how to clean them (DESIGN.md 4.13.2). */
  storage: { readUsage: () => Promise<UsageView>; clean: () => Promise<CleanedView> };
  /** The model endpoints and what can be done with them (DESIGN.md 4.10.3). */
  endpoints: EndpointsApi;
  /** The web search services and what can be done with them (DESIGN.md 4.10.4). */
  search: SearchApi;
  /** The rules that can be deleted, by layer (DESIGN.md 4.8.3). */
  rules: RulesApi;
  /** The update check and skipped version (DESIGN.md 4.18.3). */
  updates: {
    api: Pick<UpdateApi, "checkManual" | "clearSkip" | "status">;
    version: string;
    onAvailable: (info: UpdateInfo) => void;
  };
  /** Opens scrolled to this section, when something sends the person there. */
  initialSection?: "endpoints" | "keys" | "search";
  /** Why the file was not used, when it was not. */
  problem: string | null;
  sessionsPath: string;
  /** Choosing the folder for session records (DESIGN.md 4.13.1). */
  sessionsDir: {
    custom: boolean;
    pick: () => Promise<string | null>;
    choose: (dir: string | null) => Promise<void>;
  };
  onChange: (patch: Partial<Settings>) => Promise<void>;
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const [active, setActive] = useState<Section>(initialSection ?? "appearance");
  const [failure, setFailure] = useState<string | null>(null);
  // What the slider and the number field show while they are being edited.
  const [lines, setLines] = useState(String(settings.scrollbackLines));
  const [linesBad, setLinesBad] = useState(false);
  const closeRef = useRef<HTMLButtonElement>(null);
  const sectionRefs = useRef<Partial<Record<Section, HTMLElement | null>>>({});
  const paneRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    closeRef.current?.focus();
  }, []);
  // A saved value that changes under the panel (a failed save putting it back)
  // is what the controls show.
  useEffect(() => {
    setLines(String(settings.scrollbackLines));
    setLinesBad(false);
  }, [settings.scrollbackLines]);

  const save = async (patch: Partial<Settings>): Promise<boolean> => {
    try {
      await onChange(patch);
      setFailure(null);
      return true;
    } catch (reason) {
      setFailure(asSettingsError(reason).message);
      // The saved values did not change, so an effect keyed on them will not
      // fire: put the typed ones back by hand.
      setLines(String(settings.scrollbackLines));
      return false;
    }
  };

  const goTo = (section: Section) => {
    setActive(section);
    // Scroll the content pane only. scrollIntoView also scrolls the card
    // (overflow hidden), which cut off its header.
    const target = sectionRefs.current[section];
    const pane = paneRef.current;
    if (target && pane) {
      pane.scrollTo({ top: target.offsetTop - pane.offsetTop });
    }
  };

  useEffect(() => {
    if (initialSection !== undefined) {
      goTo(initialSection);
    }
    // Only on open: later changes of the prop do not move the pane.
  }, []);

  const saveLines = () => {
    const value = parseScrollback(lines);
    if (value === null) {
      setLinesBad(true);
      return;
    }
    setLinesBad(false);
    if (value !== settings.scrollbackLines) {
      void save({ scrollbackLines: value });
    }
  };

  const language: SettingsLanguage = settings.language ?? (i18n.language === "zh" ? "zh" : "en");
  const theme: SettingsTheme = settings.theme ?? "dark";
  const section = (id: Section) => (el: HTMLElement | null) => {
    sectionRefs.current[id] = el;
  };

  return (
    <div className="srx-dialog-backdrop srx-dialog-backdrop--center">
      <div
        className="srx-set"
        ref={drag.cardRef}
        style={drag.cardStyle}
        role="dialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            onClose();
          }
        }}
      >
        <div className="srx-set__hd" {...drag.handleProps}>
          <Icon name="settings" size={16} />
          <h2 id={`${ids}-title`}>{t("settings.title")}</h2>
          <button type="button" className="srx-set__x" ref={closeRef} aria-label={t("app.close")} onClick={onClose}>
            ✕
          </button>
        </div>
        <div className="srx-set__body">
          <nav className="srx-set__nav" aria-label={t("settings.nav")}>
            {GROUPS.map((group) => (
              <div key={group.id} role="group" aria-label={t(`settings.groups.${group.id}`)}>
                <div className="srx-set__group" aria-hidden="true">
                  {t(`settings.groups.${group.id}`)}
                </div>
                {group.sections.map((id) => (
                  <button
                    key={id}
                    type="button"
                    aria-current={active === id ? "true" : undefined}
                    onClick={() => goTo(id)}
                  >
                    {t(`settings.sections.${id}`)}
                  </button>
                ))}
              </div>
            ))}
          </nav>
          <div className="srx-set__main" ref={paneRef}>
            {(problem !== null || failure !== null) && (
              <p role="alert" className="srx-set__alert">
                {failure ?? problem}
              </p>
            )}

            <section ref={section("appearance")} aria-labelledby={`${ids}-s-appearance`}>
              <h3 id={`${ids}-s-appearance`}>{t("settings.sections.appearance")}</h3>
              <div className="srx-set__grid">
                <label htmlFor={`${ids}-lang`}>{t("settings.language")}</label>
                <Select
                  id={`${ids}-lang`}
                  value={language}
                  onChange={(e) => void save({ language: e.target.value as SettingsLanguage })}
                >
                  <option value="zh">{t("language.chinese")}</option>
                  <option value="en">{t("language.english")}</option>
                </Select>
                <label htmlFor={`${ids}-theme`}>{t("settings.theme")}</label>
                <Select
                  id={`${ids}-theme`}
                  value={theme}
                  onChange={(e) => void save({ theme: e.target.value as SettingsTheme })}
                >
                  <option value="dark">{t("theme.dark")}</option>
                  <option value="light">{t("theme.light")}</option>
                  <option value="system">{t("theme.system")}</option>
                </Select>
              </div>
            </section>

            <section ref={section("storage")} aria-labelledby={`${ids}-s-storage`}>
              <h3 id={`${ids}-s-storage`}>{t("settings.sections.storage")}</h3>
              <div className="srx-set__grid">
                <label htmlFor={`${ids}-path`}>{t("settings.path")}</label>
                <SessionsPath
                  id={`${ids}-path`}
                  path={sessionsPath}
                  custom={sessionsDir.custom}
                  pick={sessionsDir.pick}
                  choose={sessionsDir.choose}
                />
                <label htmlFor={`${ids}-keep`}>{t("settings.keep")}</label>
                <Select
                  id={`${ids}-keep`}
                  value={settings.retention}
                  onChange={(e) => void save({ retention: e.target.value as Settings["retention"] })}
                >
                  {RETENTIONS.map((r) => (
                    <option key={r} value={r}>
                      {t(`settings.retention.${r}`)}
                    </option>
                  ))}
                </Select>
                <label htmlFor={`${ids}-keepconv`}>{t("settings.keepConversations")}</label>
                <Select
                  id={`${ids}-keepconv`}
                  value={settings.conversationRetention}
                  onChange={(e) => void save({ conversationRetention: e.target.value as Settings["retention"] })}
                >
                  {RETENTIONS.map((r) => (
                    <option key={r} value={r}>
                      {t(`settings.retention.${r}`)}
                    </option>
                  ))}
                </Select>
              </div>
              <Storage
                retention={settings.retention}
                conversationRetention={settings.conversationRetention}
                readUsage={storage.readUsage}
                clean={storage.clean}
              />
            </section>

            <section ref={section("terminal")} aria-labelledby={`${ids}-s-terminal`}>
              <h3 id={`${ids}-s-terminal`}>{t("settings.sections.terminal")}</h3>
              <TerminalFont
                family={settings.fontFamily}
                size={settings.fontSize}
                sizeMin={FONT_SIZE_MIN}
                sizeMax={FONT_SIZE_MAX}
                onFamily={(fontFamily) => void save({ fontFamily })}
                onSize={(fontSize) => save({ fontSize })}
              />
              <div className="srx-set__grid">
                <label htmlFor={`${ids}-lines`}>{t("settings.scrollback")}</label>
                <div>
                  <input
                    id={`${ids}-lines`}
                    className="srx-set__num"
                    inputMode="numeric"
                    value={lines}
                    aria-invalid={linesBad}
                    aria-describedby={linesBad ? `${ids}-lines-err` : undefined}
                    onChange={(e) => setLines(e.target.value)}
                    onBlur={saveLines}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        saveLines();
                      }
                    }}
                  />
                  {linesBad && (
                    <p id={`${ids}-lines-err`} className="srx-set__err">
                      {t("settings.scrollbackInvalid", { min: SCROLLBACK_MIN, max: SCROLLBACK_MAX })}
                    </p>
                  )}
                </div>
                <span aria-hidden="true" />
                <label className="srx-set__check">
                  <input
                    type="checkbox"
                    checked={settings.confirmClose}
                    onChange={(e) => void save({ confirmClose: e.target.checked })}
                  />
                  {t("settings.confirmClose")}
                </label>
                <span aria-hidden="true" />
                <label className="srx-set__check">
                  <input
                    type="checkbox"
                    checked={settings.offerSavePassword}
                    onChange={(e) => void save({ offerSavePassword: e.target.checked })}
                  />
                  {t("settings.offerSavePassword")}
                </label>
                <span aria-hidden="true" />
                <label className="srx-set__check">
                  <input
                    type="checkbox"
                    checked={settings.skipWelcome}
                    onChange={(e) => void save({ skipWelcome: e.target.checked })}
                  />
                  {t("settings.skipWelcome")}
                </label>
              </div>
            </section>

            <section
              ref={section("keys")}
              role="region"
              aria-labelledby={`${ids}-s-keys`}
            >
              <h3 id={`${ids}-s-keys`}>{t("settings.sections.keys")}</h3>
              <Shortcuts
                bindings={keymap.bindings}
                problem={keymap.problem}
                available={availableCommands}
                save={keymap.save}
                reset={keymap.reset}
                pause={keymap.pause}
              />
            </section>

            <section ref={section("endpoints")} aria-labelledby={`${ids}-s-endpoints`}>
              <h3 id={`${ids}-s-endpoints`}>{t("settings.sections.endpoints")}</h3>
              <Endpoints api={endpoints} />
            </section>

            <section ref={section("search")} aria-labelledby={`${ids}-s-search`}>
              <h3 id={`${ids}-s-search`}>{t("settings.sections.search")}</h3>
              <Search api={search} />
            </section>

            <section ref={section("rules")} aria-labelledby={`${ids}-s-rules`}>
              <h3 id={`${ids}-s-rules`}>{t("settings.sections.rules")}</h3>
              <Rules api={rules} />
            </section>

            <section ref={section("updates")} aria-labelledby={`${ids}-s-updates`}>
              <h3 id={`${ids}-s-updates`}>{t("settings.sections.updates")}</h3>
              <Updates
                api={updates.api}
                version={updates.version}
                checkOnStart={settings.checkUpdatesOnStart}
                onCheckOnStart={(on) => void save({ checkUpdatesOnStart: on })}
                onAvailable={updates.onAvailable}
              />
            </section>
          </div>
        </div>
      </div>
    </div>
  );
}
