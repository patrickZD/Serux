import "../theme/dialog.css";
import "./whatsNew.css";

import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { WhatsNewArt } from "./WhatsNewArt";
import { PAGE_MS, pageTextKeys, whatsNewFor, type WhatsNewEntry, type WhatsNewPage } from "./whatsNewContent";

/** The name of the key on its cap. */
const ESC_KEY = "Esc";

/** How often the time spent on a page is counted and drawn in the dot. */
const TICK_MS = 100;

function prefersReducedMotion(): boolean {
  return typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** What holds the countdown back, and how long this page has been shown. */
interface Clock {
  elapsed: number;
  hovering: boolean;
  focusing: boolean;
}

const currentDot = (dots: RefObject<HTMLDivElement | null>) =>
  dots.current?.querySelector<HTMLElement>('[aria-current="true"]') ?? null;

/**
 * Counts the time on a page while `auto` is on and nothing holds it back, draws
 * it in the current dot, and calls `onElapsed` when the page has had its time.
 */
function useCountdown(
  auto: boolean,
  clock: RefObject<Clock>,
  dots: RefObject<HTMLDivElement | null>,
  onElapsed: () => void,
) {
  const elapsedRef = useRef(onElapsed);
  elapsedRef.current = onElapsed;
  useEffect(() => {
    if (!auto) {
      return undefined;
    }
    const id = setInterval(() => {
      const c = clock.current;
      if (c.hovering || c.focusing) {
        return;
      }
      c.elapsed += TICK_MS;
      if (c.elapsed >= PAGE_MS) {
        elapsedRef.current();
      } else {
        currentDot(dots)?.style.setProperty("--srx-wn-p", `${(c.elapsed / PAGE_MS) * 100}%`);
      }
    }, TICK_MS);
    return () => clearInterval(id);
  }, [auto, clock, dots]);
}

/**
 * Which page is shown and whether it turns by itself. It turns every `PAGE_MS`
 * until the person turns a page, and waits while the pointer is on the card or
 * a button has the keyboard focus. With reduced motion it never turns by itself.
 */
function useCarousel(total: number) {
  const [reduced] = useState(prefersReducedMotion);
  const [at, setAt] = useState(0);
  const [auto, setAuto] = useState(!reduced);
  const atRef = useRef(0);
  const clock = useRef<Clock>({ elapsed: 0, hovering: false, focusing: false });
  const dots = useRef<HTMLDivElement>(null);

  const go = (index: number, byHand: boolean) => {
    atRef.current = Math.max(0, Math.min(total - 1, index));
    clock.current.elapsed = 0;
    setAt(atRef.current);
    if (byHand) {
      setAuto(false);
    }
  };

  // Without a countdown the dot is drawn full; with one it starts empty.
  useLayoutEffect(() => {
    if (auto) {
      currentDot(dots)?.style.setProperty("--srx-wn-p", "0%");
    }
  }, [at, auto]);

  useCountdown(auto, clock, dots, () => (atRef.current >= total - 1 ? setAuto(false) : go(atRef.current + 1, false)));

  return { at, reduced, go, dots, clock };
}

/** Takes the focus when it opens and gives it back to what had it when it goes. */
function useFocusKeeper() {
  const card = useRef<HTMLElement>(null);
  useEffect(() => {
    const before = document.activeElement;
    card.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) {
        before.focus();
      }
    };
  }, []);
  return card;
}

/** Escape closes; the arrow keys turn the page by hand. */
function useCarouselKeys(at: number, go: (index: number, byHand: boolean) => void, onClose: () => void) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      } else if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
        go(at + (e.key === "ArrowRight" ? 1 : -1), true);
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  });
}

/** Keeps Tab on the card's own buttons. */
function trapTab(e: React.KeyboardEvent<HTMLElement>) {
  if (e.key !== "Tab") {
    return;
  }
  const buttons = Array.from(e.currentTarget.querySelectorAll<HTMLElement>("button:not(:disabled)"));
  const first = buttons[0];
  const last = buttons[buttons.length - 1];
  const active = document.activeElement;
  if (e.shiftKey && (active === first || active === e.currentTarget)) {
    e.preventDefault();
    last?.focus();
  } else if (!e.shiftKey && active === last) {
    e.preventDefault();
    first?.focus();
  }
}

/**
 * The what's-new carousel (DESIGN.md 3.1.13, mockup figure 4). It is fixed in
 * the middle and cannot be moved: it is the exception in 3.1.12. The pictures
 * and the text ship with the app and nothing is requested while it is open.
 * Every way out calls `onClose`, which records the version as seen.
 */
export function WhatsNew({
  version,
  onClose,
  onOpenSettings,
}: {
  version: string;
  onClose: () => void;
  /** Opens a part of the settings, from the last page: the one the release names. */
  onOpenSettings?: (section: WhatsNewEntry) => void;
}) {
  const { t } = useTranslation();
  const pages = whatsNewFor(version)?.pages ?? [];
  const c = useCarousel(pages.length);
  const card = useFocusKeeper();
  useCarouselKeys(c.at, c.go, onClose);

  const page = pages[c.at];
  if (page === undefined) {
    return null;
  }
  const text = pageTextKeys(version, page.id);
  const last = c.at === pages.length - 1;

  return (
    <div className="srx-dialog-backdrop srx-wn__backdrop">
      <section
        ref={card}
        role="dialog"
        aria-modal="true"
        aria-roledescription="carousel"
        aria-label={t("whatsNew.dialog")}
        data-motion={c.reduced ? "reduced" : "full"}
        tabIndex={-1}
        className="srx-wn"
        onMouseEnter={() => (c.clock.current.hovering = true)}
        onMouseLeave={() => (c.clock.current.hovering = false)}
        onFocus={(e) => (c.clock.current.focusing = e.target !== e.currentTarget)}
        onBlur={() => (c.clock.current.focusing = false)}
        onKeyDown={trapTab}
      >
        <Hero pages={pages} at={c.at} reduced={c.reduced} onClose={onClose} />
        <div className="srx-wn__txt" aria-live="polite">
          <span className="srx-wn__chip">{t("whatsNew.chip", { version, current: c.at + 1, total: pages.length })}</span>
          <h2>{t(text.title)}</h2>
          <p>{t(text.body)}</p>
        </div>
        <Footer
          titles={pages.map((p) => t(pageTextKeys(version, p.id).title))}
          at={c.at}
          dots={c.dots}
          go={(i) => c.go(i, true)}
          onClose={onClose}
          entry={last ? whatsNewFor(version)?.entry : undefined}
          onOpenSettings={onOpenSettings}
        />
        <div className="srx-wn__hint">
          <kbd>{"←"}</kbd> <kbd>{"→"}</kbd> {t("whatsNew.hintFlip")}
          {"　"}
          <kbd>{ESC_KEY}</kbd> {t("whatsNew.hintClose")}
        </div>
      </section>
    </div>
  );
}

/** The 720 by 300 picture area: every page side by side, one in view. */
function Hero({
  pages,
  at,
  reduced,
  onClose,
}: {
  pages: readonly WhatsNewPage[];
  at: number;
  reduced: boolean;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="srx-wn__hero">
      <div
        className="srx-wn__slides"
        style={{
          width: `${pages.length * 100}%`,
          translate: `${(-at * 100) / pages.length}% 0`,
          transition: reduced ? "none" : undefined,
        }}
      >
        {pages.map((p) => (
          <div key={p.id} className="srx-wn__slide" aria-hidden="true">
            <WhatsNewArt id={p.art} />
          </div>
        ))}
      </div>
      <button type="button" className="srx-wn__x" aria-label={t("whatsNew.close")} onClick={onClose}>
        <Icon name="close" size={14} />
      </button>
    </div>
  );
}

function Footer({
  titles,
  at,
  dots,
  go,
  onClose,
  entry,
  onOpenSettings,
}: {
  titles: readonly string[];
  at: number;
  dots: RefObject<HTMLDivElement | null>;
  go: (index: number) => void;
  onClose: () => void;
  /** Set on the last page only. */
  entry: WhatsNewEntry | undefined;
  onOpenSettings: ((section: WhatsNewEntry) => void) | undefined;
}) {
  const { t } = useTranslation();
  const last = at === titles.length - 1;
  return (
    <div className="srx-wn__ft">
      <div className="srx-wn__dots" ref={dots}>
        {titles.map((title, i) => (
          <button
            key={title}
            type="button"
            className="srx-wn__dot"
            aria-current={i === at}
            aria-label={t("whatsNew.page", { n: i + 1, title })}
            onClick={() => go(i)}
          />
        ))}
      </div>
      {!last && (
        <button type="button" className="srx-wn__btn srx-wn__btn--ghost" onClick={onClose}>
          {t("whatsNew.skip")}
        </button>
      )}
      {at > 0 && (
        <button type="button" className="srx-wn__btn" onClick={() => go(at - 1)}>
          {t("whatsNew.prev")}
        </button>
      )}
      {entry !== undefined && onOpenSettings !== undefined && (
        <button
          type="button"
          className="srx-wn__btn"
          onClick={() => {
            onClose();
            onOpenSettings(entry);
          }}
        >
          {t(`whatsNew.entry.${entry}`)}
        </button>
      )}
      <button
        type="button"
        className="srx-wn__btn srx-wn__btn--primary"
        onClick={() => (last ? onClose() : go(at + 1))}
      >
        {t(last ? "whatsNew.start" : "whatsNew.next")}
      </button>
    </div>
  );
}
