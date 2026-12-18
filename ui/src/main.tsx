import "./theme/page.css";
import "./theme/tokens.css";
import "./theme/scrollbar.css";
import "./theme/tick.css";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { initI18n } from "./i18n";

const rootElement = document.getElementById("root");
if (rootElement === null) {
  throw new Error("index.html is missing the #root element");
}

function mountApp(root: HTMLElement): void {
  // Resources must be ready before the first render so no key is shown raw.
  void initI18n().then(() => {
    createRoot(root).render(
      <StrictMode>
        <App />
      </StrictMode>,
    );
  });
}

// T9 benchmark page: development builds only, removed from release bundles.
if (import.meta.env.DEV && window.location.hash === "#bench") {
  void import("./bench/main").then((m) => m.mountBench(rootElement));
} else if (import.meta.env.DEV && window.location.hash.startsWith("#serial-dialog")) {
  // Dialog preview with fixed data (mockup figure 7). Development builds only.
  void initI18n().then(async () => {
    const { SerialDialogPreview } = await import("./preview/SerialDialogPreview");
    createRoot(rootElement).render(<SerialDialogPreview />);
  });
} else if (import.meta.env.DEV && window.location.hash.startsWith("#terminal")) {
  // The real terminal fed fixed bytes. Development builds only.
  void initI18n().then(async () => {
    const { TerminalPreview } = await import("./preview/TerminalPreview");
    createRoot(rootElement).render(<TerminalPreview />);
  });
} else if (import.meta.env.DEV && window.location.hash.startsWith("#devices")) {
  // Device screens with an in-memory backend (mockup figure 8). Development builds only.
  void initI18n().then(async () => {
    const { installFakeBackend } = await import("./preview/fakeBackend");
    const { DevicePreview } = await import("./preview/DevicePreview");
    installFakeBackend();
    createRoot(rootElement).render(<DevicePreview />);
  });
} else if (import.meta.env.DEV && window.location.hash.startsWith("#endpoints")) {
  // The model endpoints section with an in-memory backend. Development builds only.
  void initI18n().then(async () => {
    const { EndpointsPreview } = await import("./preview/EndpointsPreview");
    createRoot(rootElement).render(<EndpointsPreview />);
  });
} else if (import.meta.env.DEV && window.location.hash.startsWith("#welcome")) {
  // The welcome page with fixed recent sessions (mockup figure 2). Development builds only.
  void initI18n().then(async () => {
    const { WelcomePreview } = await import("./preview/WelcomePreview");
    createRoot(rootElement).render(<WelcomePreview />);
  });
} else if (import.meta.env.DEV && window.location.hash.startsWith("#search")) {
  // The web search settings page with fixed services (mockup figure 14). Development builds only.
  void initI18n().then(async () => {
    const { SearchPreview } = await import("./preview/WelcomePreview");
    createRoot(rootElement).render(<SearchPreview />);
  });
} else if (import.meta.env.DEV && window.location.hash.startsWith("#ai-panel")) {
  // The AI sidebar with the conversation of mockup figure 5. Development builds only.
  void initI18n().then(async () => {
    const { AiPanelPreview } = await import("./preview/AiPanelPreview");
    createRoot(rootElement).render(<AiPanelPreview />);
  });
} else if (import.meta.env.DEV && window.location.hash.startsWith("#device-bar")) {
  // The device bar with fixed devices (mockup figure 5). Development builds only.
  void initI18n().then(async () => {
    const { DeviceBarPreview } = await import("./preview/DeviceBarPreview");
    createRoot(rootElement).render(<DeviceBarPreview />);
  });
} else if (import.meta.env.DEV && window.location.hash.startsWith("#ai-stress")) {
  // The side panel on the real store under a burst of events, to hunt a render loop. Development builds only.
  void initI18n().then(async () => {
    const { AiStressPreview } = await import("./preview/AiStressPreview");
    createRoot(rootElement).render(<AiStressPreview />);
  });
} else if (import.meta.env.DEV && window.location.hash.startsWith("#todo-preview")) {
  // The task list and the suggested follow-ups, to watch the transitions. Development builds only.
  void initI18n().then(async () => {
    const { TodoPreview } = await import("./preview/TodoPreview");
    createRoot(rootElement).render(<TodoPreview />);
  });
} else if (import.meta.env.DEV && window.location.hash.startsWith("#tabs")) {
  // The tab bar with three tabs, to try moving them. Development builds only.
  void initI18n().then(async () => {
    const { TabsPreview } = await import("./preview/WelcomePreview");
    createRoot(rootElement).render(<TabsPreview />);
  });
} else {
  mountApp(rootElement);
}
