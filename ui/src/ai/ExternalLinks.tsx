import "../theme/dialog.css";

import { createContext, useCallback, useContext, useId, useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { useDraggable } from "../theme/useDraggable";
import { needsConfirm } from "./externalLink";
import { openExternalUrl } from "./externalLinkApi";

/** What a link click needs to know (DESIGN.md 4.9.15). */
export interface ExternalLinksValue {
  /**
   * Click on a link that passed the check; opens it or asks first. `onFailed`
   * is called when the system could not open it, so the link can say so.
   */
  request: (href: string, host: string, onFailed?: () => void) => void;
}

// Without a provider nothing opens: a link can only be activated where a host exists to ask.
const Ctx = createContext<ExternalLinksValue>({ request: () => undefined });

export function useExternalLinks(): ExternalLinksValue {
  return useContext(Ctx);
}

/**
 * Opens links on a click. `trustedHosts` are the hosts of sources tools
 * returned in this conversation and `allowedDomains` the person's own list; a
 * click on any other host asks first. `open` is injected so tests never start a browser.
 */
export function ExternalLinksProvider({
  children,
  trustedHosts = EMPTY_HOSTS,
  allowedDomains = EMPTY_DOMAINS,
  open = openExternalUrl,
}: {
  children: ReactNode;
  trustedHosts?: ReadonlySet<string>;
  allowedDomains?: readonly string[];
  open?: (href: string) => Promise<void>;
}) {
  const [pending, setPending] = useState<{ href: string; onFailed: () => void } | null>(null);
  const request = useCallback(
    (href: string, host: string, onFailed: () => void = noop) => {
      if (needsConfirm(host, trustedHosts, allowedDomains)) {
        setPending({ href, onFailed });
      } else {
        // A refusal from Rust repeats the UI's rules, so it is not expected; the link says so.
        open(href).catch(onFailed);
      }
    },
    [trustedHosts, allowedDomains, open],
  );
  const value = useMemo(() => ({ request }), [request]);
  return (
    <Ctx.Provider value={value}>
      {children}
      {pending !== null && (
        <OpenLinkDialog
          href={pending.href}
          onCancel={() => setPending(null)}
          onOpen={() => {
            setPending(null);
            open(pending.href).catch(pending.onFailed);
          }}
        />
      )}
    </Ctx.Provider>
  );
}

const noop = () => undefined;
const EMPTY_HOSTS: ReadonlySet<string> = new Set();
const EMPTY_DOMAINS: readonly string[] = [];

/** Asks before opening a link whose host did not come from search. Cancel has the focus. */
function OpenLinkDialog({ href, onCancel, onOpen }: { href: string; onCancel: () => void; onOpen: () => void }) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  return (
    <div className="srx-dialog-backdrop">
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        aria-describedby={`${ids}-msg`}
        className="srx-nf srx-nf--narrow"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.preventDefault();
            onCancel();
          }
        }}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <Icon name="warning" size={16} />
          <h2 id={`${ids}-title`}>{t("ai.link.title")}</h2>
          <button type="button" className="srx-nf__x" aria-label={t("app.close")} onClick={onCancel}>
            <Icon name="close" size={14} />
          </button>
        </div>
        <div className="srx-nf__bd">
          <p id={`${ids}-msg`} className="srx-nf__notice">
            {t("ai.link.body")}
          </p>
          {/* Text node only: the address is model output (RL-15). */}
          <p className="srx-md__dialogurl">{href}</p>
        </div>
        <div className="srx-nf__ft">
          <button type="button" autoFocus onClick={onCancel}>
            {t("ai.link.cancel")}
          </button>
          <button type="button" onClick={onOpen}>
            {t("ai.link.open")}
          </button>
        </div>
      </div>
    </div>
  );
}
