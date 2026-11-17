import "./theme/tokens.css";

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
} else {
  mountApp(rootElement);
}
