import { useTranslation } from "react-i18next";

import { Icon, type IconName } from "../theme/Icon";
import type { SkillExportTarget } from "./api";
import { EXPORT_TARGETS } from "./skillDraft";

const TARGET_ICONS: Record<SkillExportTarget, IconName> = {
  "claude-code": "layers",
  codex: "terminal",
  cursor: "edit",
  folder: "download",
};

/**
 * The list of export targets (ADR-0074 D22): three platforms and a picked
 * folder, each a card with a line icon, the platform name and the destination
 * it copies to (AgentMix ExportPanel style). The accessible name is only the
 * platform name.
 */
export function SkillExportMenu(props: {
  name: string;
  busy: boolean;
  onPick: (target: SkillExportTarget) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="srx-ai__exportmenu" role="group" aria-label={t("ai.skill.export.pick", { name: props.name })}>
      {EXPORT_TARGETS.map((target) => (
        <button
          key={target}
          type="button"
          className="srx-ai__exportitem"
          aria-label={t(`ai.skill.export.target.${target}`)}
          disabled={props.busy}
          onClick={() => props.onPick(target)}
        >
          <span className="srx-ai__exportname">
            <Icon name={TARGET_ICONS[target]} size={14} />
            {t(`ai.skill.export.target.${target}`)}
          </span>
          <span className="srx-ai__exportwhere">{t(`ai.skill.export.where.${target}`, { name: props.name })}</span>
        </button>
      ))}
      <button type="button" className="srx-ai__exportcancel" onClick={props.onCancel}>
        {t("ai.skill.draft.cancel")}
      </button>
    </div>
  );
}

/** The yes/no to overwrite `<name>/SKILL.md` in the target (ADR-0074 D23). */
export function SkillExportConfirm(props: {
  name: string;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="srx-ai__skillconfirm" role="alertdialog" aria-label={t("ai.skill.export.replaceTitle")}>
      <p>
        <Icon name="warning" size={13} />
        {t("ai.skill.export.replace", { name: props.name })}
      </p>
      <span className="srx-ai__skillacts">
        <button type="button" className="srx-ai__btn--quiet" onClick={props.onCancel}>
          {t("ai.skill.draft.cancel")}
        </button>
        <button
          type="button"
          className="srx-ai__btn--primary"
          disabled={props.busy}
          onClick={props.onConfirm}
        >
          {t("ai.skill.export.overwrite")}
        </button>
      </span>
    </div>
  );
}

/** What an export said: a failure kind or the done line. */
export function SkillExportNote(props: { error: string | null; done: { target: SkillExportTarget; files: number } | null }) {
  const { t } = useTranslation();
  if (props.error !== null) {
    return (
      <p role="alert" className="srx-ai__skillerr">
        {t(`ai.skill.errorKind.${props.error}`)}
      </p>
    );
  }
  if (props.done !== null) {
    return (
      <p role="status" className="srx-ai__skillok">
        <Icon name="check" size={13} />
        {t("ai.skill.export.done", {
          target: t(`ai.skill.export.target.${props.done.target}`),
          files: props.done.files,
        })}
      </p>
    );
  }
  return null;
}
