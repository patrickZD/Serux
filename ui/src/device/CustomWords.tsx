import "./device.css";

import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";

/**
 * Add and remove custom words (DESIGN.md 4.11, F-LLM-05). Controlled: it
 * reports the new list and ignores blanks and repeats. The backend still
 * applies its own limits and says so if a word is refused.
 */
export function CustomWords({
  terms,
  onChange,
}: {
  terms: string[];
  onChange: (next: string[]) => void;
}) {
  const { t } = useTranslation();
  const [word, setWord] = useState("");

  const add = () => {
    const next = word.trim();
    setWord("");
    if (next === "" || terms.includes(next)) {
      return;
    }
    onChange([...terms, next]);
  };

  return (
    <div className="srx-ai__words-box">
      <div className="srx-ai__add">
        <input
          type="text"
          aria-label={t("aiEgress.wordInput")}
          value={word}
          onChange={(e) => setWord(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              // Enter must not submit a form around this editor.
              e.preventDefault();
              add();
            }
          }}
        />
        <button type="button" onClick={add}>
          {t("aiEgress.addWord")}
        </button>
      </div>
      <ul className="srx-ai__words">
        {terms.map((w) => (
          <li key={w} className="srx-ai__word">
            <span>{w}</span>
            <button
              type="button"
              aria-label={t("aiEgress.removeWord", { word: w })}
              onClick={() => onChange(terms.filter((x) => x !== w))}
            >
              <Icon name="close" size={10} />
            </button>
          </li>
        ))}
      </ul>
      <p className="srx-nf__hint">{t("aiEgress.wordHint")}</p>
    </div>
  );
}
