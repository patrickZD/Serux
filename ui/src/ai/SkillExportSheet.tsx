import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { AiApi, ConvKey } from "./api";
import { SkillExportConfirm, SkillExportMenu, SkillExportNote } from "./SkillExportMenu";
import { useSkillExport } from "./useSkillExport";

/**
 * Export from a personal Skill row of `/skills` (DESIGN.md 4.9.7, ADR-0074 D21).
 * A sheet over the AI panel: pick a target, maybe confirm an overwrite, read the
 * result. Closes on Esc.
 */
export function SkillExportSheet(props: { api: AiApi; convKey: ConvKey; name: string; onClose: () => void }) {
  const { t } = useTranslation();
  const ex = useSkillExport(props.api, props.convKey);
  const { onClose } = props;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  return (
    <section className="srx-ai__exportsheet" role="dialog" aria-label={t("ai.skill.export.title", { name: props.name })}>
      <header className="srx-ai__exporthead">
        <span className="srx-ai__drawertitle">
          <Icon name="download" size={13} />
          {t("ai.skill.export.title", { name: props.name })}
        </span>
        <button type="button" className="srx-ai__iconbtn" aria-label={t("ai.skill.draft.close")} title={t("ai.skill.draft.close")} onClick={onClose}>
          <Icon name="close" size={14} />
        </button>
      </header>
      <div className="srx-ai__exportbody">
        {ex.confirm !== null ? (
          <SkillExportConfirm
            name={ex.confirm.name}
            busy={ex.busy}
            onConfirm={() => void ex.confirmReplace()}
            onCancel={ex.cancelConfirm}
          />
        ) : (
          <>
            <SkillExportMenu name={props.name} busy={ex.busy} onPick={(target) => void ex.pick(props.name, target)} onCancel={onClose} />
            <SkillExportNote error={ex.error} done={ex.done} />
          </>
        )}
      </div>
    </section>
  );
}
