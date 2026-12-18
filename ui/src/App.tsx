import "./shell/shell.css";

import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";

import pkg from "../../package.json";
import { getCatalog, setDeviceAi, updateDevice, type Catalog } from "./device/api";
import { AiPanel } from "./ai/AiPanel";
import { liveModeApi } from "./ai/modeApi";
import { useMode } from "./ai/useMode";
import { findChat } from "./ai/findChat";
import { resumeMessage } from "./ai/history";
import { chatNav } from "./ai/chatNav";
import { reopenChat } from "./ai/reopenChat";
import { useReferences } from "./ai/useReferences";
import { useRevealOnWaiting } from "./ai/useRevealOnWaiting";
import { conversationResume, liveAiApi, type ConvKey } from "./ai/api";
import { createConversationStore, tabMarks } from "./ai/conversationStore";
import { DeviceModal } from "./device/DeviceModal";
import { ErrorBoundary } from "./shell/ErrorBoundary";
import { useRecentConversations } from "./shell/useRecentConversations";
import { needsLanguageChoice } from "./i18n";
import { exportApi } from "./export/api";
import { ExportDialog } from "./export/ExportDialog";
import { getKeymap, setKeymap } from "./keys/api";
import { CommandPalette, type PaletteConnection, type PaletteDevice } from "./palette/CommandPalette";
import { useKeymap, type KeyHandler } from "./keys/useKeymap";
import { getSettings, pickSessionsDir, setSessionsDir, setSettings } from "./settings/api";
import { SettingsModal } from "./settings/SettingsModal";
import { useSettings } from "./settings/useSettings";
import { LanguagePrompt } from "./i18n/LanguagePrompt";
import {
  DEFAULT_DISPLAY,
  DEFAULT_LINE,
  DEFAULT_SEND_OPTIONS,
  asOpenFailure,
  failureWords,
  lastSerial,
  listPorts,
  openSerial,
  type SerialSessionForm,
} from "./serial/api";
import { defaultConnectionName } from "./serial/rules";
import { NewSerialDialog } from "./serial/NewSerialDialog";
import { getConnectionSettings, listSessions, type ConnectionSettings, type SessionView } from "./shell/api";
import { NewSessionDialog, type NewSessionKind } from "./shell/NewSessionDialog";
import { RecoveryNotice } from "./shell/RecoveryNotice";
import { SessionEnded } from "./shell/SessionEnded";
import { endedKeyAction } from "./shell/ended";
import { reopenSerial } from "./shell/reopenSerial";
import { useReconnect } from "./shell/useReconnect";
import { TabBar } from "./shell/TabBar";
import { TimelinePanel } from "./timeline";
import { TitleBar } from "./shell/TitleBar";
import { useCloseConfirm } from "./shell/useCloseConfirm";
import { tauriWindow } from "./shell/windowApi";
import { aiConnectionOpen, aiConversationKey, aiDeviceOf } from "./shell/sessions";
import { LocalEnded } from "./shell/LocalEnded";
import { localFailureWords, openLocalShell } from "./shell/localShell";
import { useLaunchItems } from "./shell/useLaunchItems";
import { useShell } from "./shell/useShell";
import { useWhatsNew } from "./shell/useWhatsNew";
import { WhatsNew } from "./shell/WhatsNew";
import { whatsNewFor } from "./shell/whatsNewContent";
import {
  answerPrompt,
  asFailure,
  onConnectionState,
  onPrompt,
  openSsh,
  reconnectSsh,
  type SshSessionForm,
} from "./ssh/api";
import { NewSshDialog } from "./ssh/NewSshDialog";
import { PromptHost } from "./ssh/PromptHost";
import { bannerFor } from "./terminal/banner";
import {
  attachTerminal,
  closeSession,
  reattachTerminal,
  type ByteSink,
  type TerminalConnection,
} from "./terminal/channel";
import { BottomPanel } from "./terminal/BottomPanel";
import { liveMirrorApi } from "./terminal/mirrorApi";
import { TerminalPanel, type AttachConnection, type TerminalCommands } from "./terminal/TerminalPanel";
import { StatsStore } from "./terminal/connectionStats";
import { instrumentAttach } from "./terminal/instrument";
import { useInlineChat } from "./terminal/useInlineChat";
import { useViewPrefs } from "./terminal/viewPrefs";
import { viewMenuActions, viewMenuChecked } from "./shell/viewMenu";
import { AboutDialog } from "./shell/AboutDialog";
import { UpdateChip } from "./shell/UpdateChip";
import { liveUpdateApi } from "./shell/updateApi";
import { useUpdateCheck } from "./shell/useUpdateCheck";
import { ThemePrompt } from "./theme/ThemePrompt";
import { needsThemeChoice, useTheme } from "./theme/useTheme";
import { CloseConfirm } from "./shell/CloseConfirm";
import { ConnectionSettingsDialog } from "./shell/ConnectionSettingsDialog";
import { DeviceBar } from "./shell/DeviceBar";
import { usePaneLayout } from "./shell/paneLayout";
import { Splitter } from "./shell/Splitter";
import { listRecent, type RecentEntry } from "./shell/recent";
import { liveEndpointsApi } from "./settings/endpointsApi";
import { liveRulesApi } from "./settings/rulesApi";
import { liveSearchApi } from "./settings/searchApi";
import { storageClean, storageUsage } from "./settings/storageApi";
import { StatusBar } from "./shell/StatusBar";
import { Toolstrip } from "./shell/Toolstrip";
import { Home } from "./shell/Home";
import { Welcome } from "./shell/Welcome";

type Dialog = "serial" | "ssh" | null;

/** The AI panel starts folded in a window narrower than this (DESIGN.md 3.6). */
const AI_FOLD_BELOW_PX = 1200;

const EMPTY_CATALOG: Catalog = { devices: [], tags: [], modelSuggestions: [], softwareVersionSuggestions: [] };

const settingsApi = { get: getSettings, set: setSettings, setSessionsDir };
const keymapApi = { get: getKeymap, set: setKeymap };
const storageApi = { readUsage: storageUsage, clean: storageClean };

/** The menu items that run a registered command, so the menu can show its keys. */
const MENU_COMMANDS: Readonly<Record<string, string>> = {
  "file.settings": "settings.open",
  "session.new": "session.new",
  "session.next-tab": "terminal.next_tab",
  "session.close-tab": "terminal.close_tab",
  "view.sidebar": "device.toggle_sidebar",
  "view.ai-sidebar": "ai.toggle_sidebar",
  "tools.palette": "palette.open",
};

/**
 * What a panel does to take hold of a connection, per connection id. A
 * connection opened from a dialog hands over its own stream; one found after a
 * reload is attached again through the backend (DESIGN.md 4.14.3).
 */
type Takers = Map<string, AttachConnection>;

export function App({ whatsNewVersion = pkg.version }: { whatsNewVersion?: string } = {}) {
  const { t } = useTranslation();
  const [devicesOpen, setDevicesOpen] = useState(false);
  // The timeline tab (T172, DESIGN.md 3.1.21): shown instead of a terminal pane.
  const [showTimeline, setShowTimeline] = useState(false);
  // "View in mirror bar" of the task timeline: which call of which SSH tab to show (DESIGN.md 3.6.4).
  const [mirrorReveal, setMirrorReveal] = useState<{ connection: string; callId: string; nonce: number } | null>(null);
  const [dialog, setDialog] = useState<Dialog>(null);
  // The session type dialog: open or not, and the control to give the focus back to (DESIGN.md 3.1.17).
  const [chooser, setChooser] = useState<{ opener: HTMLElement | null; local?: boolean } | null>(null);
  const toolNewRef = useRef<HTMLButtonElement>(null);
  const toolDevicesRef = useRef<HTMLButtonElement>(null);
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  // The model picked in the AI panel becomes the device's own endpoint (F-DEV-07). The other
  // AI settings are sent back as they are, so nothing else about the device changes.
  const rememberEndpoint = useCallback(
    async (deviceId: string, endpointId: string) => {
      const device = catalog?.devices.find((d) => d.id === deviceId);
      if (device === undefined) {
        return;
      }
      const next = await setDeviceAi(deviceId, {
        endpoint: endpointId,
        redactionOff: device.redactionOff ?? [],
        customTerms: device.customTerms ?? [],
      });
      setCatalog(next);
    },
    [catalog],
  );
  // The left bar is open at start. Only the window knows it: not written to disk.
  const [barCollapsed, setBarCollapsed] = useState(false);
  // The AI sidebar on the right folds the same way (DESIGN.md 3.6).
  // Below 1200 px the terminal would be left too narrow beside the AI panel (DESIGN.md 3.6).
  const [aiCollapsed, setAiCollapsed] = useState(() => window.innerWidth < AI_FOLD_BELOW_PX);
  // Changes when the settings close, so the panel looks again for a model endpoint.
  const [endpointsVersion, setEndpointsVersion] = useState(0);
  // The AI conversations of the window, one per serial or SSH tab and the general one (ADR-0062).
  // A tab's stream is attached when the tab is first shown and kept until the tab closes.
  const [aiStore] = useState(() => createConversationStore(liveAiApi));
  useEffect(() => () => aiStore.dispose(), [aiStore]);
  // The dot after each tab's name (ADR-0062 B7). Each tab reads its own, so the window and the
  // terminals are not drawn again when a conversation changes.
  const aiMarks = useMemo(() => tabMarks(aiStore), [aiStore]);
  // The key the sidebar draws, read when a card arrives; set below once the tabs are known.
  const aiKey = useRef<ConvKey>(null);
  // Quoted terminal text for the next AI message goes to the conversation shown and is kept with
  // it, so a switch of tabs and back finds it again (T60, DESIGN.md 3.6).
  const refs = useReferences({
    list: {
      get: () => aiStore.get(aiKey.current).references,
      set: (next) => aiStore.patch(aiKey.current, { references: next }),
    },
    reveal: () => setAiCollapsed(false),
    hasConnection: (id) => shell.tabs.some((x) => x.connectionId === id),
    select: (id) => {
      setDevicesOpen(false);
      shell.select(id);
    },
  });
  // Set once a tab has been opened: from then on the AI sidebar is shown (AC-89).
  // A local terminal counts, so its selection can be asked about (AC-150).
  const [aiShown, setAiShown] = useState(false);
  const paneLayout = usePaneLayout({
    devbarCollapsed: barCollapsed,
    aiVisible: aiShown,
    aiCollapsed,
  });
  // The device a new serial session starts on, when it was opened from the bar.
  const [dialogDevice, setDialogDevice] = useState<string | undefined>(undefined);
  // Open the device manager in edit mode for a specific device (T190).
  // ADR-0071: the bottom panel is fully hidden by default, toggled via Ctrl+`.
  const [bottomOpen, setBottomOpen] = useState(false);
  // ADR-0071 D1: the selected local terminal inside the bottom panel.
  const [localSelected, setLocalSelected] = useState<string | null>(null);
  // Why the dialog opened instead of the last connection (F-SER-11); none when it needs no reason.
  const [dialogNotice, setDialogNotice] = useState<string | undefined>(undefined);
  // What the person last used, from the session records (DESIGN.md 4.14.4).
  const [recent, setRecent] = useState<RecentEntry[]>([]);
  // Said when a recent session's device is gone; cleared by the next thing opened.
  const [recentNotice, setRecentNotice] = useState<string | null>(null);
  // Recent AI conversations for the welcome page (Plan B, DESIGN.md 3.7).
  const deviceNameOf = useCallback(
    (id: string) => catalog?.devices.find((d) => d.id === id)?.name ?? null,
    [catalog],
  );
  const recentConversations = useRecentConversations(deviceNameOf);
  // The shells this computer can start, for every entry that opens a local terminal (v0.2.5).
  const launch = useLaunchItems();
  const [settingsOpen, setSettingsOpen] = useState(false);
  // Where the settings open when something sends the person to one section.
  const [settingsAt, setSettingsAt] = useState<"endpoints" | "keys" | "search" | undefined>(undefined);
  // Once a session has been open in this window, closing the last one leads to
  // the home page and not back to the first-start welcome (DESIGN.md 3.1.11).
  const [everOpenedState, setEverOpened] = useState(false);
  const [exportOpen, setExportOpen] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  // 0 shows the device list; a bigger number opens the new-device form, and a new number
  // opens it afresh (Device, New device).
  const [newDeviceKey, setNewDeviceKey] = useState(0);
  // Copy, paste and find of each terminal, for the Edit menu. Plain functions, not state.
  const termCommands = useRef<Record<string, TerminalCommands>>({});
  // The AI panel's own "stop the running turn", for the `ai.stop` key and the palette (T65).
  const stopAiTurn = useRef<(() => boolean) | null>(null);
  const registerStop = useCallback((stop: (() => boolean) | null) => {
    stopAiTurn.current = stop;
  }, []);
  // The palette lists the devices as they are when it opens, so a device made a
  // moment ago is there. `null` means closed.
  const [paletteDevices, setPaletteDevices] = useState<PaletteDevice[] | null>(null);
  // What had the focus before the palette opened, to give it back on close.
  const beforePalette = useRef<Element | null>(null);
  // The first-run prompts are asked only once the settings file has been read:
  // a person who already chose, and whose choice is in the file, is not asked again.
  const [languageDone, setLanguageDone] = useState(false);
  const [themeDone, setThemeDone] = useState(false);
  // The banner of a connection opened in this window, kept so it is printed once.
  const [banners, setBanners] = useState<Record<string, string>>({});
  // How many times a connection was reopened in place. The panel's key carries it,
  // so the reopened connection gets a fresh screen (DESIGN.md 3.1.18).
  const [reopened, setReopened] = useState<Record<string, number>>({});
  const [takers] = useState<Takers>(() => new Map());
  // Applies the stored theme, or dark on a fresh install, before first paint.
  useTheme();

  const tabsNow = useRef<readonly SessionView[]>([]);
  // A serial or SSH tab's conversation ends with its tab (ADR-0062 B5): once the
  // connection closed, so does the conversation. A tab that stays open keeps it.
  // The record stays in the history. Every path that closes a connection uses this,
  // not the bare `closeSession`: a hub tab left holding its conversation made a later
  // resume of that conversation answer "open in another tab" with nothing open.
  const closeSessionAndChat = useCallback(
    async (connectionId: string) => {
      const key = aiConversationKey(tabsNow.current.find((x) => x.connectionId === connectionId));
      await closeSession(connectionId);
      if (key !== null) {
        void aiStore.close(key);
      }
    },
    [aiStore],
  );
  const shell = useShell({
    listSessions,
    closeSession: closeSessionAndChat,
    onConnectionState,
  });
  tabsNow.current = shell.tabs;

  // ADR-0071: local terminals always go in the bottom panel (like Cursor).
  const localTabs = shell.tabs.filter((t) => t.kind === "local");
  const deviceTabs = shell.tabs.filter((t) => t.kind !== "local");

  // ADR-0071 D1: keep localSelected in sync — if the selected local tab is gone, pick another.
  // The effect updates the backing state; the derived value below is what the JSX reads,
  // so the render never sees a stale selection (avoids a one-frame flash on tab close).
  useEffect(() => {
    if (localSelected !== null && !localTabs.some((t) => t.connectionId === localSelected)) {
      setLocalSelected(localTabs[0]?.connectionId ?? null);
    }
  }, [localTabs, localSelected]);

  // Derived: the effective local tab ID, valid for this render even when the
  // backing state hasn't caught up yet (the effect above fires one frame later).
  const activeLocalId = useMemo(() => {
    if (localSelected !== null && localTabs.some((t) => t.connectionId === localSelected)) {
      return localSelected;
    }
    return localTabs[0]?.connectionId ?? null;
  }, [localTabs, localSelected]);

  // ADR-0071: close the bottom panel when the last local terminal is removed,
  // so the next toggle starts from a clean hidden state.
  useEffect(() => {
    if (localTabs.length === 0 && bottomOpen) {
      setBottomOpen(false);
    }
  }, [localTabs.length, bottomOpen]);

  // Text or HEX, the encoding and the time column, per connection (DESIGN.md 3.1.15).
  const viewPrefs = useViewPrefs();
  const prefsOfRef = useRef(viewPrefs.prefsOf);
  prefsOfRef.current = viewPrefs.prefsOf;
  // Byte totals, connected time and terminal size of each connection, for the status bar.
  const [stats] = useState(() => new StatsStore());
  useEffect(() => {
    if (shell.tabs.length > 0) {
      setEverOpened(true);
    }
  }, [shell.tabs.length]);
  // Derived in the same render as the tab: setting it only from the effect left one commit
  // where Welcome still showed next to the new bottom panel, then swapped to Home (a flash).
  const everOpened = everOpenedState || shell.tabs.length > 0;
  const config = useSettings(settingsApi);
  // The what's-new pages wait for the settings file and for the language and theme questions.
  const firstRunPending = (!languageDone && needsLanguageChoice()) || (!themeDone && needsThemeChoice());
  const whatsNew = useWhatsNew({
    version: whatsNewVersion,
    seen: config.settings.whatsNewSeen,
    ready: config.loaded && !firstRunPending,
    save: (version) => config.update({ whatsNewSeen: version }),
  });

  // The device list for the bar and the dialogs: read at start and whenever the
  // device manager is closed, since that is where devices change.
  const reloadCatalog = useCallback(() => {
    void getCatalog()
      .then(setCatalog)
      .catch(() => setCatalog((c) => c ?? { devices: [], tags: [], modelSuggestions: [], softwareVersionSuggestions: [] }));
  }, []);
  useEffect(reloadCatalog, [reloadCatalog]);

  const openDialog = useCallback(
    (which: Exclude<Dialog, null>) => {
      setDialogDevice(undefined);
      setDialogNotice(undefined);
      setRecentNotice(null);
      // The dialogs choose a device, so they need the list. Asked when needed so
      // a device made a moment ago is there.
      void getCatalog()
        .then(setCatalog)
        .catch(() => setCatalog((c) => c ?? { devices: [], tags: [], modelSuggestions: [], softwareVersionSuggestions: [] }));
      setDialog(which);
    },
    [],
  );

  // A second request while it is open changes nothing: the dialog is modal and does not stack.
  const openChooser = useCallback((opener: HTMLElement | null) => setChooser((c) => c ?? { opener }), []);
  const openChooserFromKey = useCallback(() => {
    const active = document.activeElement;
    openChooser(active instanceof HTMLElement && active !== document.body ? active : toolNewRef.current);
  }, [openChooser]);
  const closeChooser = useCallback(() => {
    chooser?.opener?.focus();
    setChooser(null);
  }, [chooser]);
  // The dialog's own list: it shows a failure itself, and closes only once the shell is open.
  const openLocalFromChooser = async (itemId: string) => {
    await openLocalFrom(itemId);
    setChooser(null);
  };
  const pickSessionKind = useCallback(
    (kind: NewSessionKind) => {
      setChooser(null);
      openDialog(kind);
    },
    [openDialog],
  );

  const openPalette = useCallback(() => {
    // A second Ctrl+K while it is open does nothing: the box has the focus and
    // handles its own keys, and this runs only from outside it.
    setPaletteDevices((open) => {
      if (open === null) {
        beforePalette.current = document.activeElement;
      }
      return open ?? [];
    });
    void getCatalog()
      .then((c) =>
        setPaletteDevices(
          c.devices.map((d) => ({
            id: d.id,
            name: d.name,
            modelNo: d.modelNo,
            tags: d.tags.map((id) => c.tags.find((tag) => tag.id === id)?.name ?? "").filter((n) => n !== ""),
          })),
        ),
      )
      // Without the list the palette still has the commands and the open connections.
      .catch(() => {});
  }, []);

  const closePalette = useCallback(() => {
    setPaletteDevices(null);
    const before = beforePalette.current;
    beforePalette.current = null;
    if (before instanceof HTMLElement) {
      before.focus();
    }
  }, []);

  // Read at start, and again when the last tab closes and the welcome page comes
  // back, since what was just used belongs at the top of it.
  const noTabs = shell.loaded && shell.tabs.length === 0;
  useEffect(() => {
    if (!noTabs) {
      return;
    }
    let alive = true;
    // Without the list the page and the palette just have no recent entries.
    void listRecent()
      .then((list) => alive && setRecent(list))
      .catch(() => alive && setRecent([]));
    return () => {
      alive = false;
    };
  }, [noTabs]);

  const openRecent = useCallback(
    (sessionName: string) => {
      const entry = recent.find((r) => r.sessionName === sessionName);
      if (entry === undefined) {
        return;
      }
      if (!(catalog?.devices ?? []).some((d) => d.id === entry.deviceId)) {
        setRecentNotice(t("shell.recentGone", { name: entry.deviceName }));
        return;
      }
      openDialog(entry.kind);
      setDialogDevice(entry.deviceId);
    },
    [recent, catalog, openDialog, t],
  );

  const take = useMemo(
    () =>
      (connectionId: string): AttachConnection =>
        instrumentAttach(
          (id, sink) => {
            const own = takers.get(connectionId);
            return own !== undefined ? own(id, sink) : reattachTerminal(id, sink);
          },
          connectionId,
          stats,
          () => prefsOfRef.current(connectionId).view.mode === "hex",
        ),
    [takers, stats],
  );

  // The connected time starts when a tab's status becomes connected (DESIGN.md 3.1.15).
  useEffect(() => {
    for (const tab of shell.tabs) {
      stats.noteStatus(tab.connectionId, tab.status, Date.now());
    }
  }, [shell.tabs, stats]);

  const connected = (
    opened: { connectionId: string; bytes: Parameters<typeof attachTerminal>[1]; early: readonly { bytes: Uint8Array; receivedAtMs: number }[]; takeOver: (s: ByteSink) => void },
    view: SessionView,
    banner: string,
    /** The tab this one takes the place of: a local terminal started again. */
    replacing?: string,
  ) => {
    // The panel takes the stream once: first what arrived while the open call was
    // returning, then everything live.
    takers.set(
      opened.connectionId,
      async (_id: string, sink: ByteSink): Promise<{ connection: TerminalConnection; truncated: boolean }> => {
        for (const e of opened.early) {
          sink(e.bytes, e.receivedAtMs);
        }
        opened.takeOver(sink);
        return { connection: attachTerminal(opened.connectionId, opened.bytes), truncated: false };
      },
    );
    setBanners((b) => ({ ...b, [opened.connectionId]: banner }));
    if (replacing === undefined) {
      shell.open(view);
    } else {
      shell.replace(replacing, view);
    }
    setDialog(null);
  };

  const openSerialFrom = async (form: SerialSessionForm) => {
    let opened;
    try {
      opened = await openSerial(form);
    } catch (reason) {
      throw asOpenFailure(reason);
    }
    connected(
      opened,
      {
        connectionId: opened.connectionId,
        deviceId: form.deviceId,
        kind: "serial",
        name: form.connectionName,
        status: "connected",
        reason: null,
        target: form.port,
      },
      bannerFor({
        kind: "serial",
        version: pkg.version,
        port: form.port,
        baud: form.line.baudRate,
        dataBits: form.line.dataBits,
        parity: form.line.parity,
        stopBits: form.line.stopBits,
      }),
    );
  };

  // A terminal on this computer (ADR-0049). It has no device, no banner and no
  // record: the tab is the whole of it.
  const openLocalFrom = async (itemId: string, replacing?: string) => {
    const opened = await openLocalShell(itemId);
    // ADR-0071: local terminals always open in the bottom panel.
    setLocalSelected(opened.connectionId);
    setBottomOpen(true);
    connected(
      opened,
      {
        connectionId: opened.connectionId,
        kind: "local",
        name: opened.label,
        status: "connected",
        reason: null,
        target: opened.target,
        launchItem: itemId,
      },
      "",
      replacing,
    );
  };
  // R on a local terminal that ended: the same shell again, in the same place. The new
  // one is opened first, so a shell that will not start leaves the old tab as it was;
  // the old one is closed in the backend after. Resolves with a sentence when it failed.
  const restartLocal = async (tab: SessionView): Promise<string | null> => {
    if (tab.launchItem === undefined) {
      return localFailureWords("unknownItem", t);
    }
    try {
      await openLocalFrom(tab.launchItem, tab.connectionId);
    } catch (reason) {
      return localFailureWords(asOpenFailure(reason).kind, t);
    }
    await closeSessionAndChat(tab.connectionId).catch(() => undefined);
    return null;
  };
  // An entry that has no list of its own opens the first shell. A failure is told on
  // the page in the person's language; the backend's English is never shown.
  const openFirstLocal = async () => {
    const [first] = launch.items.length > 0 ? launch.items : await launch.refresh();
    if (first === undefined) {
      return;
    }
    setRecentNotice(null);
    try {
      await openLocalFrom(first.id);
    } catch (reason) {
      setRecentNotice(localFailureWords(asOpenFailure(reason).kind, t));
    }
  };
  // The Welcome and Home cards: with more than one shell on this computer the person picks
  // one in the new-session dialog (list already open); with one, it opens at once.
  const openLocalEntry = async () => {
    const items = launch.items.length > 0 ? launch.items : await launch.refresh();
    if (items.length > 1) {
      setChooser((c) => c ?? { opener: null, local: true });
      return;
    }
    await openFirstLocal();
  };

  // Double-click on a device in the bar: reopen its last serial connection with
  // the saved port and line (F-SER-11). Anything that stops that opens the
  // dialog on the device instead, with the reason when there is one.
  const lastOpening = useRef(false);
  const openLastSerial = async (deviceId: string) => {
    if (lastOpening.current) {
      return;
    }
    lastOpening.current = true;
    const fallback = (notice?: string) => {
      openDialog("serial");
      setDialogDevice(deviceId);
      setDialogNotice(notice);
    };
    try {
      const last = await lastSerial(deviceId).catch(() => null);
      if (last === null) {
        fallback();
        return;
      }
      const ports = await listPorts().catch(() => null);
      if (ports === null) {
        fallback(t("serial.failure.other"));
        return;
      }
      if (!ports.some((p) => p.name === last.port)) {
        fallback(t("serial.lastPortGone", { port: last.port }));
        return;
      }
      const taken = shell.tabs.filter((x) => x.kind === "serial").map((x) => x.name);
      const { port, ...settings } = last;
      try {
        await openSerialFrom({
          deviceId,
          connectionName: defaultConnectionName(deviceId, taken),
          port,
          line: { ...DEFAULT_LINE, ...settings },
          display: DEFAULT_DISPLAY,
          send: DEFAULT_SEND_OPTIONS,
        });
      } catch (reason) {
        fallback(failureWords(asOpenFailure(reason).kind, t));
      }
    } finally {
      lastOpening.current = false;
    }
  };

  // The dialog a device in the bar opens: the kind of its newest session, so a
  // device last used over SSH is not offered a serial port. No history: serial.
  const kindFor = async (deviceId: string): Promise<"serial" | "ssh"> => {
    const recent = await listRecent().catch(() => []);
    return recent.find((r) => r.deviceId === deviceId)?.kind === "ssh" ? "ssh" : "serial";
  };
  const openNewFor = async (deviceId: string) => {
    const kind = await kindFor(deviceId);
    openDialog(kind);
    setDialogDevice(deviceId);
  };
  // Double-click: a serial device reopens its last port; an SSH one has no saved
  // address to reopen, so it gets the same dialog as a click.
  const openLast = async (deviceId: string) => {
    if ((await kindFor(deviceId)) === "ssh") {
      await openNewFor(deviceId);
      return;
    }
    await openLastSerial(deviceId);
  };

  // The settings window of an open connection (F-SER-12). It is for one connection at a time.
  const [settingsOf, setSettingsOf] = useState<string | null>(null);
  const settingsTab = shell.tabs.find((x) => x.connectionId === settingsOf);
  // Apply: close the old connection, then open it again with the new settings. The window has
  // already asked the person to confirm the disconnect. A serial reopen uses the same form the
  // new-session dialog submits; an SSH reopen asks for its secret like any open (RL-03).
  const applySettings = async (tab: SessionView, next: ConnectionSettings) => {
    if (tab.deviceId === undefined) {
      return;
    }
    const deviceId = tab.deviceId;
    const name = tab.name;
    if (next.kind === "serial") {
      const view = viewPrefs.prefsOf(tab.connectionId);
      await shell.close(tab.connectionId);
      const { kind: _kind, port, newline, localEcho, charDelayMs, lineDelayMs, ...line } = next;
      void _kind;
      await openSerialFrom({
        deviceId,
        connectionName: name,
        port,
        line,
        display: {
          ...DEFAULT_DISPLAY,
          mode: view.view.mode === "hex" ? "hex" : "text",
          perLineTimestamp: view.showTimes,
        },
        send: { newline, localEcho, charDelayMs, lineDelayMs },
      });
    } else {
      // A key is not kept anywhere, so a key connection goes back to the dialog to choose it again.
      await shell.close(tab.connectionId);
      if (next.auth === "publicKey") {
        openDialog("ssh");
        setDialogDevice(deviceId);
        return;
      }
      await openSshFrom({
        deviceId,
        connectionName: name,
        host: next.host.trim(),
        port: next.port,
        user: next.user.trim(),
        auth: next.auth === "keyboardInteractive" ? { kind: "keyboardInteractive" } : { kind: "password" },
        cols: 80,
        rows: 24,
      });
    }
    setSettingsOf(null);
  };

  const openSshFrom = async (form: SshSessionForm) => {
    let opened;
    try {
      opened = await openSsh(form);
    } catch (reason) {
      throw asFailure(reason);
    }
    connected(
      opened,
      {
        connectionId: opened.connectionId,
        deviceId: form.deviceId,
        kind: "ssh",
        name: form.connectionName,
        status: "connected",
        reason: null,
        target: `${form.user}@${form.host}:${form.port}`,
      },
      bannerFor({
        kind: "ssh",
        version: pkg.version,
        user: form.user,
        host: form.host,
        port: form.port,
      }),
    );
  };

  // The commands that have something to run today (DESIGN.md 4.19.1). A command
  // missing here does not take its key, so the terminal still gets it.
  const selectedTab = shell.tabs.find((x) => x.connectionId === shell.selected);
  // The active session of the selected tab's device, for the timeline tab.
  const deviceForTimeline = selectedTab?.deviceId ?? null;
  const activeSession = deviceForTimeline !== null
    ? recent.find((r) => r.deviceId === deviceForTimeline)?.sessionName ?? null
    : null;
  // The timeline panel is opened on demand. It follows the tab and chat in front, so its title
  // always names the conversation it shows (DESIGN.md 3.1.21).
  const openTimeline = useCallback(() => setShowTimeline(true), []);
  const selectConnection = useCallback((id: string) => {
    shell.select(id);
  }, [shell]);
  // The timeline's "go to conversation" (T172). An open chat that holds the id is switched to.
  // Otherwise the conversation goes into a NEW chat of the action's tab, so the chat being read
  // keeps its conversation; a refused resume closes that chat again. The result is `true` when
  // shown, or the i18n key of why not.
  const jumpToConversation = useCallback(
    async (conversationId: string, connection: string): Promise<boolean | string> => {
      const keys = shell.tabs.flatMap((tab) => aiConversationKey(tab) ?? []);
      const open = findChat(aiStore, keys, conversationId);
      if (open !== null) {
        setShowTimeline(false);
        shell.select(open.key);
        aiStore.switchChat(open.key, open.handle);
        return true;
      }
      // The record names the connection; a tab that is not open any more cannot take a chat.
      if (!keys.includes(connection)) {
        return resumeMessage({ kind: "unknown_connection" });
      }
      const reopened = await reopenChat(aiStore, (key, id) => conversationResume(key, id), connection, conversationId);
      if (!reopened.ok) {
        return resumeMessage(reopened.failure);
      }
      setShowTimeline(false);
      shell.select(connection);
      return true;
    },
    [shell, aiStore],
  );
  const shownKey = aiConversationKey(selectedTab);
  // The open serial and SSH tabs the `@` menu may link to the shown chat (ADR-0069). Local
  // terminals are never offered (RL-20), nor an ended connection.
  const linkCandidates = useMemo(
    () =>
      shell.tabs
        .filter((t) => t.kind !== "local" && t.connectionId !== shownKey && t.status !== "disconnected" && t.status !== "error")
        .map((t) => ({ id: t.connectionId, name: t.name })),
    [shell.tabs, shownKey],
  );
  const timelineOpen = showTimeline && shownKey !== null;
  aiKey.current = shownKey;
  // A card that waits for the person opens a folded sidebar: the approve button is only there
  // (DESIGN.md 3.6, AC-226). Check ALL conversations, not just the shown one, so an approval
  // card on a background tab also reveals the sidebar and switches to that tab.
  const allConvKeys = useMemo(
    () => shell.tabs.flatMap((tab) => aiConversationKey(tab) ?? []),
    [shell.tabs],
  );
  useRevealOnWaiting(aiStore, shownKey, allConvKeys, () => setAiCollapsed(false), (key) => {
    // Switch to the tab whose conversation needs attention.
    const tab = shell.tabs.find((t) => aiConversationKey(t) === key);
    if (tab !== undefined) {
      shell.select(tab.connectionId);
    }
  });
  // The update chip does not interrupt a running session, so it does not wait for one
  // to end (ADR-0073 D8, 2026-12-18). A restart, however, would lose any unsent draft.
  const updateHasDraft = useSyncExternalStore(aiStore.subscribe, () =>
    [null, ...allConvKeys].some((key) => aiStore.get(key).draft.trim() !== ""),
  );
  const update = useUpdateCheck({ api: liveUpdateApi, ready: config.loaded });
  // Open serial and SSH connections: a restart closes them, and the ready popover lists them.
  const updateConnections = useMemo(
    () => shell.tabs.filter((t) => t.kind !== "local").map((t) => t.name),
    [shell.tabs],
  );
  // The permission mode of the selected tab's device, for the toolstrip and the "run" buttons (T141).
  const permission = useMode(liveModeApi, aiDeviceOf(selectedTab));
  // The inline chat under a terminal selection: one for the window, a conversation of its
  // own beside the side panel's (T149, spec Q14). Moving it to the side panel opens the panel.
  const inlineChat = useInlineChat({
    deviceOf: (id) => aiDeviceOf(shell.tabs.find((tab) => tab.connectionId === id)),
    endpointsVersion,
    onMoved: () => setAiCollapsed(false),
  });
  const closing = useCloseConfirm({
    tabs: shell.tabs,
    confirmClose: config.settings.confirmClose,
    closeTab: shell.close,
    turnOff: () => config.update({ confirmClose: false }),
    windowApi: tauriWindow,
  });
  // Reconnect a disconnected tab, serial or SSH (DESIGN.md 3.1.18). Resolves with
  // a sentence in the user's language when it did not work.
  const reconnectTab = async (connectionId: string): Promise<string | null> => {
    const tab = shell.tabs.find((x) => x.connectionId === connectionId);
    if (tab === undefined) {
      return null;
    }
    // A local terminal starts its shell again; it has no device and no port to find (DESIGN.md 3.1.18).
    if (tab.kind === "local") {
      return restartLocal(tab);
    }
    if (tab.deviceId === undefined) {
      return null;
    }
    if (tab.kind === "ssh") {
      try {
        await reconnectSsh(connectionId);
        return null;
      } catch (reason) {
        const kind = asFailure(reason).kind;
        return kind === "cancelled" ? null : t(`ssh.failed.${kind}`);
      }
    }
    return reopenSerial(
      { connectionId, deviceId: tab.deviceId, name: tab.name, target: tab.target },
      {
        listPorts,
        lastSerial,
        closeSession: closeSessionAndChat,
        open: async (form) => {
          await openSerialFrom(form);
          setReopened((r) => ({ ...r, [connectionId]: (r[connectionId] ?? 0) + 1 }));
        },
      },
      t,
    );
  };
  const reconnect = useReconnect(reconnectTab);
  // R, Enter and S on a disconnected tab, caught before the terminal can send them.
  const endedKeys = (connectionId: string, local: boolean) => (e: React.KeyboardEvent) => {
    if (!(e.target instanceof Element) || e.target.closest('[data-focus-scope="terminal"]') === null) {
      return;
    }
    const action = endedKeyAction(e.nativeEvent);
    // A local terminal has no record to save: S is left to the terminal.
    if (action === null || (local && action === "save")) {
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (e.repeat) {
      return;
    }
    if (action === "reconnect") {
      reconnect.run(connectionId);
    } else if (action === "close") {
      void closing.request(connectionId);
    } else {
      setExportOpen(true);
    }
  };
  const nextTab = () => {
    const at = shell.tabs.findIndex((x) => x.connectionId === shell.selected);
    const next = shell.tabs[(at + 1) % shell.tabs.length];
    if (shell.tabs.length > 1 && next !== undefined) {
      shell.select(next.connectionId);
    }
  };
  // The shown terminal's quote commands. They answer `false` when there is no selection, and the
  // key then goes on to the device or the input box (AC-39).
  const shownTerminal = () =>
    devicesOpen || selectedTab === undefined ? undefined : termCommands.current[selectedTab.connectionId];
  const commandHandlers: Record<string, KeyHandler> = {
    "ai.ask_on_selection": () => shownTerminal()?.ask() ?? false,
    "ai.send_to_chat": () => shownTerminal()?.send() ?? false,
    // Only while an AI action holds the connection; otherwise the key goes to the device.
    "console.takeover": () => shownTerminal()?.takeover() ?? false,
    "ai.stop": () => stopAiTurn.current?.() ?? false,
    "ai.close_chat": () => chatNav(aiStore, aiKey.current).close(),
    "ai.chat_next": () => chatNav(aiStore, aiKey.current).next(),
    "ai.chat_prev": () => chatNav(aiStore, aiKey.current).prev(),
    "settings.open": () => setSettingsOpen(true),
    "palette.open": openPalette,
    "device.toggle_sidebar": () => setBarCollapsed((c) => !c),
    "ai.toggle_sidebar": () => setAiCollapsed((c) => !c),
    "view.toggle_bottom": () => {
      if (bottomOpen) {
        setBottomOpen(false);
        return;
      }
      // ADR-0071: when opening and no local terminal exists, start the default shell first.
      if (localTabs.length === 0) {
        void openFirstLocal();
        // openFirstLocal calls openLocalFrom which sets bottomOpen=true after the shell starts.
      } else {
        setBottomOpen(true);
      }
    },
    "session.new": openChooserFromKey,
    "terminal.next_tab": nextTab,
    "terminal.close_tab": () => {
      if (selectedTab !== undefined) {
        void closing.request(selectedTab.connectionId);
      }
    },
  };
  const keymap = useKeymap(keymapApi, commandHandlers);
  // Any open tab, a local terminal included, shows the AI sidebar (AC-89, AC-150). A local
  // terminal no longer takes the selection, so the selected tab alone cannot decide this.
  const hasAnyTab = shell.tabs.length > 0;
  useEffect(() => {
    if (hasAnyTab) {
      setAiShown(true);
    }
  }, [hasAnyTab]);

  if (!config.loaded) {
    return null;
  }
  if (!languageDone && needsLanguageChoice()) {
    return (
      <LanguagePrompt
        onDone={() => {
          setLanguageDone(true);
          void config.adoptCachedChoices();
        }}
      />
    );
  }
  if (!themeDone && needsThemeChoice()) {
    return (
      <ThemePrompt
        onDone={() => {
          setThemeDone(true);
          void config.adoptCachedChoices();
        }}
      />
    );
  }

  const takenNames: Record<string, string[]> = {};
  for (const tab of shell.tabs) {
    if (tab.deviceId !== undefined) {
      (takenNames[tab.deviceId] ??= []).push(tab.name);
    }
  }
  const openPorts: Record<string, string> = {};
  for (const tab of shell.tabs) {
    if (tab.kind === "serial" && tab.target !== "" && tab.status !== "disconnected" && tab.status !== "error") {
      openPorts[tab.target] = tab.name;
    }
  }
  const serialConnections: Record<string, { name: string; state: SessionView["status"] }[]> = {};
  for (const tab of shell.tabs.filter((x) => x.kind === "serial")) {
    if (tab.deviceId !== undefined) {
      (serialConnections[tab.deviceId] ??= []).push({ name: tab.name, state: tab.status });
    }
  }

  // What acts on the shown terminal needs one: not on the welcome page, not under the device list.
  const shownId = devicesOpen ? undefined : selectedTab?.connectionId;
  const shownPrefs = viewPrefs.prefsOf(shownId ?? "");
  const terminalActions: Record<string, () => void> =
    shownId === undefined
      ? {}
      : {
          // Looked up when run: the panel hands its commands over after the first render.
          "edit.copy": () => termCommands.current[shownId]?.copy(),
          "edit.paste": () => termCommands.current[shownId]?.paste(),
          "edit.find": () => termCommands.current[shownId]?.find(),
          ...viewMenuActions(
            shownPrefs,
            (next) => viewPrefs.setView(shownId, next),
            (on) => viewPrefs.setShowTimes(shownId, on),
          ),
        };
  const viewChecked = shownId === undefined ? {} : viewMenuChecked(shownPrefs);

  // Only what works today has an action; the rest of the menu is drawn disabled.
  const menuActions: Record<string, () => void> = {
    ...terminalActions,
    "device.new": () => {
      setNewDeviceKey((k) => k + 1);
      setDevicesOpen(true);
    },
    "help.keys": () => {
      setSettingsAt("keys");
      setSettingsOpen(true);
    },
    "help.about": () => setAboutOpen(true),
    "file.exit": () => void tauriWindow.close().catch(() => {}),
    "file.export": () => setExportOpen(true),
    "file.settings": () => setSettingsOpen(true),
    "session.new": openChooserFromKey,
    "session.new-serial": () => openDialog("serial"),
    "session.new-local": () => void openFirstLocal(),
    "session.new-ssh": () => openDialog("ssh"),
    "device.manager": () => {
      setNewDeviceKey(0);
      setDevicesOpen(true);
    },
    "tools.palette": openPalette,
    ...(whatsNewFor(whatsNewVersion) === undefined ? {} : { "help.whats-new": whatsNew.show }),
    "view.sidebar": () => setBarCollapsed((c) => !c),
    "view.ai-sidebar": () => setAiCollapsed((c) => !c),
    "view.bottom-panel": () => setBottomOpen((o) => !o),
    "view.timeline": () => (selectedTab === undefined ? undefined : openTimeline()),
    // Palette entries (T65). Without a selection or a running turn they do nothing, like the keys.
    "ai.ask-selection": () => void shownTerminal()?.ask(),
    "ai.send-to-chat": () => void shownTerminal()?.send(),
    "ai.stop": () => void stopAiTurn.current?.(),
    ...(shell.tabs.length > 1 ? { "session.next-tab": nextTab } : {}),
    ...(selectedTab === undefined ? {} : { "session.close-tab": () => void closing.request(selectedTab.connectionId) }),
  };

  // The palette lists device connections; a local terminal has no device to group it under.
  const paletteConnections: PaletteConnection[] = shell.tabs.flatMap((tab) =>
    tab.deviceId === undefined || tab.kind === "local"
      ? []
      : [
          {
            connectionId: tab.connectionId,
            deviceId: tab.deviceId,
            name: tab.name,
            kind: tab.kind,
            deviceName: paletteDevices?.find((d) => d.id === tab.deviceId)?.name ?? "",
          },
        ],
  );

  // The keys of the commands that work, shown beside the menu items that run them.
  const hints: Record<string, string> = {};
  for (const [item, command] of Object.entries(MENU_COMMANDS)) {
    const bound = keymap.bindings.find((b) => b.command === command);
    if (bound !== undefined && command in commandHandlers) {
      hints[item] = bound.keys;
    }
  }

  return (
    <div className="srx-shell">
      <TitleBar
        api={tauriWindow}
        actions={menuActions}
        hints={hints}
        checked={{ ...viewChecked, "view.sidebar": !barCollapsed, "view.ai-sidebar": !aiCollapsed }}
        updateChip={
          <UpdateChip update={update} connections={updateConnections} hasDraft={updateHasDraft} />
        }
      />
      <RecoveryNotice />
      <Toolstrip
        onNew={openChooser}
        newRef={toolNewRef}
        devicesRef={toolDevicesRef}
        onDevices={() => setDevicesOpen(true)}
      />
      <div className="srx-shell__body" style={paneLayout.style}>
      <DeviceBar
        devices={catalog?.devices ?? EMPTY_CATALOG.devices}
        tags={catalog?.tags ?? EMPTY_CATALOG.tags}
        connections={deviceTabs}
        selectedConnectionId={shell.selected}
        collapsed={barCollapsed}
        onToggle={() => setBarCollapsed((c) => !c)}
        onSelectConnection={(id) => {
          setDevicesOpen(false);
          shell.select(id);
        }}
        onNewForDevice={(deviceId) => void openNewFor(deviceId)}
        onOpenLast={(deviceId) => void openLast(deviceId)}
        onConnectionSettings={setSettingsOf}
      />
      {paneLayout.devbar !== null && <Splitter {...paneLayout.devbar} label={t("shell.resizeDeviceBar")} />}
      <div className="srx-shell__main">
        <TabBar
          tabs={deviceTabs}
          selected={shell.selected}
          onSelect={selectConnection}
          onMove={shell.move}
          onClose={(id) => void closing.request(id)}
          onNew={openChooser}
          aiMarks={aiMarks}
        />
        {shell.closeError !== null && <p role="alert">{t("shell.closeFailed")}</p>}
        {recentNotice !== null && <p role="alert">{recentNotice}</p>}
        {/* Every open terminal stays mounted and only the shown one is visible, so
            switching tabs or opening the device list never closes and reopens a
            session. The timeline hides all terminals when selected.
            ADR-0071: local terminals always live in the bottom panel. */}
        {deviceTabs.map((tab) => {
          const tabHidden = timelineOpen || tab.connectionId !== shell.selected;
          const ended = tab.status === "disconnected" || tab.status === "error";
          const isLocal = false;
          return (
          <div
            key={tab.connectionId}
            className="srx-shell__pane"
            hidden={tabHidden}
            onKeyDownCapture={ended ? endedKeys(tab.connectionId, isLocal) : undefined}
          >
            <div className="srx-shell__term">
            <TerminalPanel
              key={`${tab.connectionId}#${reopened[tab.connectionId] ?? 0}`}
              connectionId={tab.connectionId}
              banner={banners[tab.connectionId]}
              scrollbackLines={config.settings.scrollbackLines}
              fontSize={config.settings.fontSize}
              fontFamily={config.settings.fontFamily}
              attach={take(tab.connectionId)}
              view={viewPrefs.prefsOf(tab.connectionId).view}
              showTimes={viewPrefs.prefsOf(tab.connectionId).showTimes}
              onCommands={(c) => {
                if (c === null) {
                  delete termCommands.current[tab.connectionId];
                } else {
                  termCommands.current[tab.connectionId] = c;
                }
              }}
              onReference={isLocal ? undefined : refs.add}
              jumpTo={refs.jump?.connection === tab.connectionId ? refs.jump : null}
              inlineChat={isLocal ? undefined : inlineChat}
            />
            </div>
            {!isLocal && tab.connectionId === shell.selected && (
              <BottomPanel
                connectionId={tab.connectionId}
                tabKind={tab.kind}
                store={aiStore}
                api={liveMirrorApi}
                onStop={() => void stopAiTurn.current?.()}
                reveal={mirrorReveal?.connection === tab.connectionId ? mirrorReveal : null}
                open={bottomOpen}
                onOpenChange={setBottomOpen}
                localShellLabel={localTabs.find((lt) => lt.connectionId === activeLocalId)?.name}
                launchItems={launch.items}
                onNewLocal={(itemId) => void openLocalFrom(itemId)}
                onKillLocal={activeLocalId !== null ? () => void closing.request(activeLocalId) : undefined}
                localTerminals={localTabs.map((lt) => ({ id: lt.connectionId, name: lt.name, active: lt.connectionId === activeLocalId }))}
                onSelectLocal={setLocalSelected}
                localContent={
                  localTabs.length > 0 ? (
                    <div className="srx-bottom__locals">
                      {localTabs.map((lt) => {
                        const ltEnded = lt.status === "disconnected" || lt.status === "error";
                        const ltActive = lt.connectionId === activeLocalId;
                        return (
                          <div key={lt.connectionId} className="srx-bottom__local-pane" hidden={!ltActive}
                            onKeyDownCapture={ltEnded ? endedKeys(lt.connectionId, true) : undefined}
                          >
                            <TerminalPanel
                              key={`${lt.connectionId}#${reopened[lt.connectionId] ?? 0}`}
                              connectionId={lt.connectionId}
                              scrollbackLines={config.settings.scrollbackLines}
                              fontSize={config.settings.fontSize}
                              fontFamily={config.settings.fontFamily}
                              attach={take(lt.connectionId)}
                              view={viewPrefs.prefsOf(lt.connectionId).view}
                              showTimes={viewPrefs.prefsOf(lt.connectionId).showTimes}
                            />
                            {ltEnded && (
                              <LocalEnded
                                exitCode={lt.exitCode ?? null}
                                busy={reconnect.busy.has(lt.connectionId)}
                                failure={reconnect.failures[lt.connectionId] ?? null}
                                onRestart={() => reconnect.run(lt.connectionId)}
                                onClose={() => void closing.request(lt.connectionId)}
                              />
                            )}
                          </div>
                        );
                      })}
                    </div>
                  ) : undefined
                }
              />
            )}
            {ended && (
              <SessionEnded
                kind={tab.kind as "serial" | "ssh"}
                reason={tab.reason}
                busy={reconnect.busy.has(tab.connectionId)}
                failure={reconnect.failures[tab.connectionId] ?? null}
                canSave
                onReconnect={() => reconnect.run(tab.connectionId)}
                onClose={() => void closing.request(tab.connectionId)}
                onSave={() => setExportOpen(true)}
              />
            )}
          </div>
          );
        })}
        {timelineOpen && shownKey !== null && selectedTab !== undefined && (
          <TimelinePanel
            store={aiStore}
            connection={shownKey}
            deviceName={deviceNameOf(selectedTab.deviceId ?? "") ?? selectedTab.name}
            sessionName={activeSession}
            onClose={() => setShowTimeline(false)}
            onJumpConversation={jumpToConversation}
            onJumpTerminal={(connection, text) => {
              // goToText selects the tab; close the panel so the terminal shows.
              if (refs.goToText(connection, text)) {
                setShowTimeline(false);
              }
            }}
          />
        )}
        {shell.loaded && deviceTabs.length === 0 && (everOpened || config.settings.skipWelcome) && (
          <Home
            version={pkg.version}
            recent={recent.map((r) => ({
              id: r.sessionName,
              kind: r.kind,
              name: r.deviceName,
              usedAtMs: Date.parse(r.startedAt),
            }))}
            devices={(catalog?.devices ?? []).map((d) => ({ id: d.id, name: d.name }))}
            keys={{
              palette: hints["tools.palette"],
              newSession: hints["session.new"],
              settings: hints["file.settings"],
            }}
            onSerial={() => openDialog("serial")}
            onSsh={() => openDialog("ssh")}
            onLocal={() => void openLocalEntry()}
            localAvailable={launch.items.length > 0}
            onOpenRecent={openRecent}
            onOpenDevice={(deviceId) => {
              openDialog("serial");
              setDialogDevice(deviceId);
            }}
          />
        )}
        {shell.loaded && deviceTabs.length === 0 && !everOpened && !config.settings.skipWelcome && (
          <Welcome
            version={pkg.version}
            recent={recent.map((r) => ({
              id: r.sessionName,
              kind: r.kind,
              name: r.deviceName,
              usedAtMs: Date.parse(r.startedAt),
            }))}
            conversations={recentConversations}
            error={shell.loadError === null ? null : t("shell.loadFailed")}
            onSerial={() => openDialog("serial")}
            onSsh={() => openDialog("ssh")}
            onLocal={() => void openLocalEntry()}
            localAvailable={launch.items.length > 0}
            onOpenRecent={openRecent}
            onAllSessions={menuActions["tools.palette"]}
            onOpenConversation={() => {}}
            onAllConversations={menuActions["tools.palette"]}
            skipWelcome={config.settings.skipWelcome}
            onSkipWelcomeChange={(skip) => config.update({ skipWelcome: skip })}
          />
        )}
        {/* ADR-0071: standalone bottom panel when no device tab is selected.
            When a device tab IS selected, the panel inside its pane handles it.
            Only render when there are local terminals to show. */}
        {(selectedTab === undefined || selectedTab.kind === "local") && localTabs.length > 0 && (
          <BottomPanel
            standalone
            connectionId={null}
            tabKind={null}
            store={aiStore}
            api={liveMirrorApi}
            onStop={() => void stopAiTurn.current?.()}
            open={bottomOpen}
            onOpenChange={setBottomOpen}
            localShellLabel={localTabs.find((lt) => lt.connectionId === activeLocalId)?.name}
            launchItems={launch.items}
            onNewLocal={(itemId) => void openLocalFrom(itemId)}
            onKillLocal={activeLocalId !== null ? () => void closing.request(activeLocalId) : undefined}
            localTerminals={localTabs.map((lt) => ({ id: lt.connectionId, name: lt.name, active: lt.connectionId === activeLocalId }))}
            onSelectLocal={setLocalSelected}
            localContent={
              localTabs.length > 0 ? (
                <div className="srx-bottom__locals">
                  {localTabs.map((lt) => {
                    const ltEnded = lt.status === "disconnected" || lt.status === "error";
                    const ltActive = lt.connectionId === activeLocalId;
                    return (
                      <div key={lt.connectionId} className="srx-bottom__local-pane" hidden={!ltActive}
                        onKeyDownCapture={ltEnded ? endedKeys(lt.connectionId, true) : undefined}
                      >
                        <TerminalPanel
                          key={`${lt.connectionId}#${reopened[lt.connectionId] ?? 0}`}
                          connectionId={lt.connectionId}
                          scrollbackLines={config.settings.scrollbackLines}
                          fontSize={config.settings.fontSize}
                          fontFamily={config.settings.fontFamily}
                          attach={take(lt.connectionId)}
                          view={viewPrefs.prefsOf(lt.connectionId).view}
                          showTimes={viewPrefs.prefsOf(lt.connectionId).showTimes}
                        />
                        {ltEnded && (
                          <LocalEnded
                            exitCode={lt.exitCode ?? null}
                            busy={reconnect.busy.has(lt.connectionId)}
                            failure={reconnect.failures[lt.connectionId] ?? null}
                            onRestart={() => reconnect.run(lt.connectionId)}
                            onClose={() => void closing.request(lt.connectionId)}
                          />
                        )}
                      </div>
                    );
                  })}
                </div>
              ) : undefined
            }
          />
        )}
        {devicesOpen && (
          <DeviceModal
            key={newDeviceKey}
            startNew={newDeviceKey > 0}
            onClose={() => {
              setDevicesOpen(false);
              reloadCatalog();
              // The window closes with the focus inside it; the button that opened it is the way back.
              requestAnimationFrame(() => toolDevicesRef.current?.focus());
            }}
          />
        )}
        <StatusBar
          count={shell.tabs.length}
          tab={devicesOpen ? undefined : selectedTab}
          stats={stats}
          prefs={viewPrefs.prefsOf(shell.selected ?? "")}
          onViewChange={(next) => shell.selected !== null && viewPrefs.setView(shell.selected, next)}
          onShowTimesChange={(on) => shell.selected !== null && viewPrefs.setShowTimes(shell.selected, on)}
        />
      </div>
      {paneLayout.ai !== null && <Splitter {...paneLayout.ai} label={t("shell.resizeAiSidebar")} />}
      {aiShown && (
        <ErrorBoundary name="ai-panel" panelClass="srx-ai">
          <AiPanel
            api={liveAiApi}
            store={aiStore}
            convKey={shownKey}
            device={aiDeviceOf(selectedTab)}
            modeApi={liveModeApi}
            mode={permission.mode}
            onMode={permission.choose}
            connectionId={shell.selected}
            deviceEndpoint={catalog?.devices.find((d) => d.id === selectedTab?.deviceId)?.endpoint ?? null}
            onRememberEndpoint={rememberEndpoint}
            deviceName={(id) => catalog?.devices.find((d) => d.id === id)?.name ?? null}
            connectionName={(id) => shell.tabs.find((tab) => tab.connectionId === id)?.name ?? null}
            linkCandidates={linkCandidates}
            connectionOpen={aiConnectionOpen(shell.tabs, shell.selected)}
            endpointsVersion={endpointsVersion}
            collapsed={aiCollapsed}
            onToggle={() => setAiCollapsed((c) => !c)}
            onJumpReference={refs.goTo}
            onJumpTerminal={refs.goToText}
            onViewMirror={
              selectedTab?.kind === "ssh"
                ? (connection, callId) => setMirrorReveal((was) => ({ connection, callId, nonce: (was?.nonce ?? 0) + 1 }))
                : undefined
            }
            onTimeline={selectedTab === undefined ? undefined : openTimeline}
            focusInput={refs.focusInput}
            onFocusDone={refs.focusDone}
            registerStop={registerStop}
            onOpenSettings={() => {
              setSettingsAt("endpoints");
              setSettingsOpen(true);
            }}
          />
        </ErrorBoundary>
      )}
      </div>
      {chooser !== null && (
        <NewSessionDialog
          localItems={launch.items}
          startWithLocal={chooser.local === true}
          onPick={pickSessionKind}
          onOpenLocal={openLocalFromChooser}
          onClose={closeChooser}
        />
      )}
      {paletteDevices !== null && (
        <CommandPalette
          devices={paletteDevices}
          connections={paletteConnections}
          recent={recent.map((r) => ({ id: r.sessionName, deviceName: r.deviceName, kind: r.kind }))}
          onOpenRecent={openRecent}
          onCommand={(id) => menuActions[id]?.()}
          onSelectConnection={shell.select}
          onOpenDevice={() => setDevicesOpen(true)}
          onClose={closePalette}
        />
      )}
      {whatsNew.open && (
        <WhatsNew
          version={whatsNewVersion}
          onClose={whatsNew.close}
          onOpenSettings={(section) => {
            setSettingsAt(section);
            setSettingsOpen(true);
          }}
        />
      )}
      {aboutOpen && (
        <AboutDialog
          version={pkg.version}
          onClose={() => setAboutOpen(false)}
          onCheckUpdate={() => liveUpdateApi.checkManual()}
          onAvailable={(info) => {
            setAboutOpen(false);
            update.show(info);
          }}
        />
      )}
      {exportOpen && (
        <ExportDialog api={exportApi} initialDeviceId={selectedTab?.deviceId} onClose={() => setExportOpen(false)} />
      )}
      {settingsOpen && (
        <SettingsModal
          settings={config.settings}
          problem={config.problem}
          sessionsPath={config.sessionsPath}
          sessionsDir={{ custom: config.sessionsCustom, pick: pickSessionsDir, choose: config.chooseSessionsDir }}
          keymap={keymap}
          availableCommands={new Set(Object.keys(commandHandlers))}
          storage={storageApi}
          endpoints={liveEndpointsApi}
          search={liveSearchApi}
          rules={liveRulesApi}
          updates={{
            api: liveUpdateApi,
            version: pkg.version,
            onAvailable: (info) => update.show(info),
          }}
          onChange={config.update}
          initialSection={settingsAt}
          onClose={() => {
            setSettingsOpen(false);
            setSettingsAt(undefined);
            setEndpointsVersion((v) => v + 1);
          }}
        />
      )}
      {/* The backend asks here, in the middle of opening or reconnecting an SSH
          connection: the host key, and a password or passphrase when none is saved.
          Without it the connection waits for an answer nobody can give. */}
      <PromptHost
        listen={onPrompt}
        answer={answerPrompt}
        onTurnOffSaveOffer={() => config.update({ offerSavePassword: false })}
      />
      {closing.pending !== null && (
        <CloseConfirm
          scope={closing.pending.scope}
          items={closing.pending.items}
          onConfirm={(dontAsk) => void closing.confirm(dontAsk)}
          onCancel={closing.cancel}
        />
      )}
      {settingsTab !== undefined && (
        <ConnectionSettingsDialog
          view={settingsTab}
          deviceName={catalog?.devices.find((d) => d.id === settingsTab.deviceId)?.name ?? settingsTab.name}
          load={getConnectionSettings}
          onApply={(next) => applySettings(settingsTab, next)}
          onClose={() => setSettingsOf(null)}
        />
      )}
      {dialog === "serial" && catalog !== null && (
        <NewSerialDialog
          catalog={catalog}
          initialDeviceId={dialogDevice}
          notice={dialogNotice}
          connections={serialConnections}
          openPorts={openPorts}
          onSubmit={openSerialFrom}
          onCancel={() => setDialog(null)}
          onTagsChange={async (deviceId, tags) => {
            const d = catalog.devices.find((x) => x.id === deviceId);
            if (d !== undefined) {
              setCatalog(
                await updateDevice(deviceId, {
                  name: d.name,
                  modelNo: d.modelNo ?? undefined,
                  softwareVersion: d.softwareVersion ?? undefined,
                  tags,
                }),
              );
            }
          }}
          onDisconnect={async (_device, name) => {
            const tab = shell.tabs.find((x) => x.kind === "serial" && x.name === name);
            if (tab !== undefined) {
              await shell.close(tab.connectionId);
            }
          }}
        />
      )}
      {dialog === "ssh" && catalog !== null && (
        <NewSshDialog
          catalog={catalog}
          initialDeviceId={dialogDevice}
          takenNames={takenNames}
          size={{ cols: 80, rows: 24 }}
          onSubmit={openSshFrom}
          onCancel={() => setDialog(null)}
        />
      )}
    </div>
  );
}
