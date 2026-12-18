import { memo, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { copyText } from "../terminal/clipboard";
import { checkExternalUrl } from "./externalLink";
import { useExternalLinks } from "./ExternalLinks";
import { parseMarkdown, type Align, type Block, type Inline } from "./markdownParse";
import { SuggestRun } from "./suggestRun";
import { CodeButtons } from "./CodeButtons";

// Safe Markdown view (DESIGN.md 3.6.1, 4.9.15, RL-15). Every string reaches the DOM as a
// React text node; there is no HTML string and no image element. A link that
// passes the check is an anchor without `href`, so the WebView can never
// navigate by itself; a click or Enter/Space asks the app to open it in the
// system browser. Any other link shows its text and URL and does nothing.

function Inlines({ nodes }: { nodes: readonly Inline[] }): ReactNode {
  return nodes.map((n, i) => {
    switch (n.t) {
      case "text":
        return n.s;
      case "br":
        return <br key={i} />;
      case "code":
        return (
          <code key={i} className="srx-md__code">
            {n.s}
          </code>
        );
      case "strong":
        return (
          <strong key={i}>
            <Inlines nodes={n.c} />
          </strong>
        );
      case "em":
        return (
          <em key={i}>
            <Inlines nodes={n.c} />
          </em>
        );
      case "link":
        return <LinkView key={i} nodes={n.c} url={n.url} />;
      case "image":
        return (
          <span key={i} className="srx-md__image">
            {n.alt}
            {n.url !== "" && <span className="srx-md__url"> ({n.url})</span>}
          </span>
        );
    }
  });
}

function plainText(nodes: readonly Inline[]): string {
  return nodes
    .map((n) => {
      switch (n.t) {
        case "text":
        case "code":
          return n.s;
        case "strong":
        case "em":
        case "link":
          return plainText(n.c);
        case "image":
          return n.alt;
        case "br":
          return " ";
      }
    })
    .join("");
}

/** A link that may open is a focusable anchor; any other is text with its URL (RL-15). */
function LinkView({ nodes, url }: { nodes: readonly Inline[]; url: string }) {
  const links = useExternalLinks();
  const failure = useFailureLine();
  const check = checkExternalUrl(url);
  if (!check.ok) {
    return (
      <span className="srx-md__link">
        <Inlines nodes={nodes} />
        {url !== "" && <span className="srx-md__url"> ({url})</span>}
      </span>
    );
  }
  const activate = () => {
    failure.clear();
    links.request(check.href, check.host, failure.show);
  };
  // The host is shown unless the link text already names it, so "click here" cannot hide the target.
  const showHost = !plainText(nodes).toLowerCase().includes(check.host);
  return (
    <>
      <a
        role="link"
        tabIndex={0}
        className="srx-md__link srx-md__link--live"
        title={check.href}
        onClick={(e) => {
          e.preventDefault();
          activate();
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            activate();
          }
        }}
      >
        {/* Only the text is underlined; the host is a note after it, still inside the click target. */}
        <span className="srx-md__linktext">
          <Inlines nodes={nodes} />
        </span>
        {showHost && <span className="srx-md__url"> ({check.host})</span>}
      </a>
      {/* Always present so a screen reader announces the text when it appears. */}
      <span role="status" aria-live="polite" className="srx-md__linkfail">
        {failure.shown ? failure.text : ""}
      </span>
    </>
  );
}

const FAILURE_LINE_MS = 4000;

/** The one-line "could not open" note of a link: shown on failure, gone after a few seconds or on the next click. */
function useFailureLine() {
  const { t } = useTranslation();
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (!shown) {
      return undefined;
    }
    const timer = setTimeout(() => setShown(false), FAILURE_LINE_MS);
    return () => clearTimeout(timer);
  }, [shown]);
  const show = useCallback(() => setShown(true), []);
  const clear = useCallback(() => setShown(false), []);
  return { shown, text: t("ai.link.failed"), show, clear };
}

function CodeBlock({ lang, text }: { lang: string; text: string }) {
  const { t } = useTranslation();
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current !== null) {
        clearTimeout(timer.current);
      }
    },
    [],
  );
  const copy = async () => {
    setState((await copyText(text)) ? "copied" : "failed");
    if (timer.current !== null) {
      clearTimeout(timer.current);
    }
    timer.current = setTimeout(() => setState("idle"), 1600);
  };
  const label = state === "copied" ? t("ai.md.copied") : state === "failed" ? t("ai.md.copyFailed") : t("ai.md.copy");
  return (
    <div className="srx-md__codeblock">
      <div className="srx-md__codebar">
        <span className="srx-md__lang">{lang}</span>
        <span className="srx-md__acts">
          <SuggestRun blockText={text} />
          <button type="button" className="srx-md__copy" aria-label={label} onClick={() => void copy()}>
            <Icon name="copy" size={14} />
            {state === "idle" ? null : <span aria-hidden="true">{label}</span>}
          </button>
          <CodeButtons lang={lang} text={text} />
        </span>
      </div>
      <pre className="srx-md__pre">
        <code>{text}</code>
      </pre>
    </div>
  );
}

type TableBlock = Extract<Block, { t: "table" }>;

const ALIGN_CLASS: Record<Align, string | undefined> = {
  left: "srx-md__cell--left",
  center: "srx-md__cell--center",
  right: "srx-md__cell--right",
  none: undefined,
};

/** A table in its own box that scrolls sideways, so a wide table does not widen the message. */
function TableView({ block }: { block: TableBlock }) {
  const { t } = useTranslation();
  const alignOf = (i: number) => ALIGN_CLASS[block.align[i] ?? "none"];
  return (
    <div className="srx-md__tablewrap" role="region" aria-label={t("ai.md.table")} tabIndex={0}>
      <table>
        <thead>
          <tr>
            {block.head.map((cell, i) => (
              <th key={i} scope="col" className={alignOf(i)}>
                <Inlines nodes={cell} />
              </th>
            ))}
          </tr>
        </thead>
        {block.rows.length > 0 && (
          <tbody>
            {block.rows.map((row, j) => (
              <tr key={j}>
                {row.map((cell, i) => (
                  <td key={i} className={alignOf(i)}>
                    <Inlines nodes={cell} />
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        )}
      </table>
    </div>
  );
}

function BlockBody({ block }: { block: Block }): ReactNode {
  switch (block.t) {
    case "p":
      return (
        <p className="srx-md__p">
          <Inlines nodes={block.c} />
        </p>
      );
    case "heading":
      return (
        <div role="heading" aria-level={block.level + 2} className={`srx-md__h srx-md__h${block.level}`}>
          <Inlines nodes={block.c} />
        </div>
      );
    case "code":
      return <CodeBlock lang={block.lang} text={block.text} />;
    case "raw":
      return <div className="srx-md__raw">{block.text}</div>;
    case "table":
      return <TableView block={block} />;
    case "hr":
      return <hr className="srx-md__hr" />;
    case "quote":
      return (
        <blockquote className="srx-md__quote">
          {block.blocks.map((b, i) => (
            <BlockView key={i} block={b} />
          ))}
        </blockquote>
      );
    case "list": {
      const items = block.items.map((item, i) => (
        <li key={i}>
          <Inlines nodes={item} />
        </li>
      ));
      return block.ordered ? (
        <ol className="srx-md__list" start={block.start}>
          {items}
        </ol>
      ) : (
        <ul className="srx-md__list">{items}</ul>
      );
    }
  }
}

/**
 * A finished block keeps its raw text while the message grows, so it is not drawn again. The
 * kind is compared too: the same lines are a paragraph while growing and a table once ended.
 */
const BlockView = memo(
  function BlockView({ block }: { block: Block }) {
    return <BlockBody block={block} />;
  },
  (a, b) => a.block.raw === b.block.raw && a.block.t === b.block.t,
);

/**
 * The message text as safe Markdown. Only the block still growing is redrawn per update.
 * `growing` says the model is still writing the text, so its last line is unfinished.
 */
export const Markdown = memo(function Markdown({ text, growing = false }: { text: string; growing?: boolean }) {
  const blocks = useMemo(() => parseMarkdown(text, { growing }), [text, growing]);
  return (
    <div className="srx-md">
      {blocks.map((b, i) => (
        <BlockView key={i} block={b} />
      ))}
    </div>
  );
});
