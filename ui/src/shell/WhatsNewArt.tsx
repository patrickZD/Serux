import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { ArtId } from "./whatsNewContent";

// The pictures of the what's-new pages (mockup figure 4). They are drawn here
// with markup and style rules that read only theme variables, so they follow the
// theme (RL-19) and need no image file. The sample device lines are made up.

const LOG_LINES = [
  "[ 12.81] usb 1-2: new device",
  "[ 13.02] nvme0: I/O timeout, reset",
  "[ 13.40] eth0: link up 1Gbps",
];
const LOG_HIT = 1;

// Sample secrets and identifiers, made up. They are device data, not interface text.
const KEY_VALUE = { name: "DB_PASSWORD=", secret: "hunter2", mask: "<REDACTED:secret_kv>" };
const BEARER = { name: "Authorization: Bearer ", secret: "eyJhbGciOi…", mask: "<REDACTED:auth_header>" };
const PRIVATE_ADDRESS = { value: "192.0.2.17", mask: "<PRIVATE_IP>" };
// What the sample local terminal shows. Shell input and output, not interface text.
const LOCAL_LINES = [
  { id: "cmd", text: "PS C:\> ping 192.0.2.1" },
  { id: "first", text: "Reply from 192.0.2.1: time<1ms" },
  { id: "second", text: "Reply from 192.0.2.1: time<1ms" },
];
// A made-up Skill command, shell input and not interface text.
const SKILL_COMMAND = "/net-debug";
const KEPT_LINE = "ssh nvidia@192.0.2.17 · lab-board-03 · SN0000000123";

function Log({ tail }: { tail?: boolean }) {
  return (
    <div className="srx-wn-art__term">
      {LOG_LINES.map((line, i) => (
        <div key={line} className={i === LOG_HIT ? "srx-wn-art__hit" : undefined}>
          {line}
        </div>
      ))}
      {tail === true && <div className="srx-wn-art__ok">{"█"}</div>}
    </div>
  );
}

function AiArt() {
  const { t } = useTranslation();
  return (
    <div className="srx-wn-art">
      <Log tail />
      <div className="srx-wn-art__chat">
        <div className="srx-wn-art__bub srx-wn-art__bub--me">{t("whatsNew.art.question")}</div>
        <div className="srx-wn-art__bub">{t("whatsNew.art.answer")}</div>
        <div className="srx-wn-art__bub srx-wn-art__bub--dim">{t("whatsNew.art.readOnly")}</div>
      </div>
    </div>
  );
}

function AskArt() {
  const { t } = useTranslation();
  return (
    <div className="srx-wn-art">
      <div className="srx-wn-art__pick">
        <Log />
        <span className="srx-wn-art__ask">{t("whatsNew.art.ask")}</span>
      </div>
      <div className="srx-wn-art__chat">
        <div className="srx-wn-art__bub">{t("whatsNew.art.citeAnswer")}</div>
        <div className="srx-wn-art__cite">
          <small>{t("whatsNew.art.cite")}</small>
          {LOG_LINES[LOG_HIT]?.slice(9)}
        </div>
      </div>
    </div>
  );
}

function HistoryArt() {
  const { t } = useTranslation();
  const rows = [1, 2, 3] as const;
  return (
    <div className="srx-wn-art srx-wn-art--column">
      <div className="srx-wn-art__search">{t("whatsNew.art.search")}</div>
      {rows.map((n) => (
        <div key={n} className={n === 1 ? "srx-wn-art__row srx-wn-art__row--on" : "srx-wn-art__row"}>
          <span>{t(`whatsNew.art.history${n}`)}</span>
          {n === 1 && <span className="srx-wn-art__tag">{t("whatsNew.art.resumed")}</span>}
          <small>{t(`whatsNew.art.history${n}Time`)}</small>
        </div>
      ))}
    </div>
  );
}

function RedactArt() {
  const { t } = useTranslation();
  return (
    <div className="srx-wn-art srx-wn-art--column">
      {[KEY_VALUE, BEARER].map((line) => (
        <div key={line.name} className="srx-wn-art__mono">
          {line.name}
          <s>{line.secret}</s> <span className="srx-wn-art__mask">{line.mask}</span>
        </div>
      ))}
      <div className="srx-wn-art__mono">{KEPT_LINE}</div>
      <small className="srx-wn-art__note">{t("whatsNew.art.kept")}</small>
    </div>
  );
}

function WebArt() {
  const { t } = useTranslation();
  const rows = [1, 2] as const;
  return (
    <div className="srx-wn-art srx-wn-art--column">
      <div className="srx-wn-art__search">{t("whatsNew.art.webQuery")}</div>
      {rows.map((n) => (
        <div key={n} className="srx-wn-art__row">
          <span>{t(`whatsNew.art.webHit${n}`)}</span>
          <small>{t(`whatsNew.art.webSite${n}`)}</small>
        </div>
      ))}
      <div className="srx-wn-art__bub">{t("whatsNew.art.webAnswer")}</div>
    </div>
  );
}

function ChooseArt() {
  const { t } = useTranslation();
  return (
    <div className="srx-wn-art srx-wn-art--column">
      <div className="srx-wn-art__bub">{t("ai.web.ask.domain", { domain: "docs.example.com" })}</div>
      <div>
        <span className="srx-wn-art__ask">{t("ai.web.ask.once")}</span>{" "}
        <span className="srx-wn-art__ask">{t("ai.web.ask.always")}</span>{" "}
        <span className="srx-wn-art__ask">{t("ai.web.ask.deny")}</span>
      </div>
      <div className="srx-wn-art__mono">
        {t("whatsNew.art.chooseBefore")} <s>{PRIVATE_ADDRESS.value}</s>{" "}
        <span className="srx-wn-art__mask">{PRIVATE_ADDRESS.mask}</span>
      </div>
      <small className="srx-wn-art__note">{t("whatsNew.art.chooseNote")}</small>
    </div>
  );
}

function LocalArt() {
  const { t } = useTranslation();
  return (
    <div className="srx-wn-art srx-wn-art--column">
      <div className="srx-wn-art__pick">
        <div className="srx-wn-art__term">
          {LOCAL_LINES.map((line) => (
            <div key={line.id} className={line.id === "first" ? "srx-wn-art__hit" : undefined}>
              {line.text}
            </div>
          ))}
        </div>
        <span className="srx-wn-art__ask">{t("whatsNew.art.ask")}</span>
      </div>
      <small className="srx-wn-art__note">{t("whatsNew.art.localNote")}</small>
    </div>
  );
}

// The sample command and its address are made up.
function RunArt() {
  const { t } = useTranslation();
  return (
    <div className="srx-wn-art srx-wn-art--column">
      <div className="srx-wn-art__row">
        <span className="srx-wn-art__ok">
          <Icon name="check" size={13} />
        </span>
        <span className="srx-wn-art__mono">{t("whatsNew.art.runRead")}</span>
      </div>
      <div className="srx-wn-art__card">
        <b>{t("whatsNew.art.runCard")}</b>
        <code className="srx-wn-art__mono">{t("whatsNew.art.runCommand")}</code>
        <div className="srx-wn-art__buttons">
          <span className="srx-wn-art__ask">{t("whatsNew.art.runApprove")}</span>
          <span className="srx-wn-art__plain">{t("whatsNew.art.runDeny")}</span>
        </div>
      </div>
    </div>
  );
}

function StopArt() {
  const { t } = useTranslation();
  return (
    <div className="srx-wn-art srx-wn-art--column">
      <div className="srx-wn-art__buttons">
        <span className="srx-wn-art__stop">{t("whatsNew.art.stopStop")}</span>
        <span className="srx-wn-art__plain">{t("whatsNew.art.stopTake")}</span>
      </div>
      <div className="srx-wn-art__row">
        <span className="srx-wn-art__ok">
          <Icon name="check" size={13} />
        </span>
        <span>{t("whatsNew.art.stopRan")}</span>
      </div>
      <div className="srx-wn-art__row">
        <span>{t("whatsNew.art.stopNot")}</span>
      </div>
      <div className="srx-wn-art__row srx-wn-art__row--unknown">
        <span>{t("whatsNew.art.stopUnknown")}</span>
      </div>
    </div>
  );
}

// The proxy address is the usual local one, not a real address of anyone.
function ProxyArt() {
  const { t } = useTranslation();
  return (
    <div className="srx-wn-art srx-wn-art--column">
      <div className="srx-wn-art__search srx-wn-art__mono">{t("whatsNew.art.proxyField")}</div>
      <small className="srx-wn-art__note">{t("whatsNew.art.proxyNote")}</small>
      <div className="srx-wn-art__row srx-wn-art__row--on">
        <span>{t("whatsNew.art.proxyAsk")}</span>
      </div>
    </div>
  );
}

function ChatsArt() {
  const { t } = useTranslation();
  return (
    <div className="srx-wn-art srx-wn-art--column">
      <div className="srx-wn-art__row srx-wn-art__row--on">
        <span>{t("whatsNew.art.chatsOne")}</span>
      </div>
      <div className="srx-wn-art__row">
        <span>{t("whatsNew.art.chatsTwo")}</span>
      </div>
      <div className="srx-wn-art__row">
        <Icon name="plus" size={13} />
        <span>{t("whatsNew.art.chatsNew")}</span>
      </div>
    </div>
  );
}

function QuestionArt() {
  const { t } = useTranslation();
  return (
    <div className="srx-wn-art srx-wn-art--column">
      <div className="srx-wn-art__card">
        <b>{t("whatsNew.art.questionTitle")}</b>
        <div className="srx-wn-art__row srx-wn-art__row--on">
          <span>{t("whatsNew.art.questionOne")}</span>
        </div>
        <div className="srx-wn-art__row">
          <span>{t("whatsNew.art.questionTwo")}</span>
        </div>
        <div className="srx-wn-art__buttons">
          <span className="srx-wn-art__ask">{t("whatsNew.art.questionSend")}</span>
          <span className="srx-wn-art__plain">{t("whatsNew.art.questionSkip")}</span>
        </div>
      </div>
    </div>
  );
}

// The Skill name is a made-up sample, not a name of anyone's.
function SkillArt() {
  const { t } = useTranslation();
  return (
    <div className="srx-wn-art srx-wn-art--column">
      <div className="srx-wn-art__search srx-wn-art__mono">{SKILL_COMMAND}</div>
      <div className="srx-wn-art__row">
        <span className="srx-wn-art__ok">
          <Icon name="check" size={13} />
        </span>
        <span>{t("whatsNew.art.skillLoaded")}</span>
      </div>
      <small className="srx-wn-art__note">{t("whatsNew.art.skillNote")}</small>
    </div>
  );
}

const ARTS: Record<ArtId, () => React.JSX.Element> = {
  ai: AiArt,
  ask: AskArt,
  history: HistoryArt,
  redact: RedactArt,
  web: WebArt,
  choose: ChooseArt,
  local: LocalArt,
  run: RunArt,
  stop: StopArt,
  proxy: ProxyArt,
  chats: ChatsArt,
  question: QuestionArt,
  skill: SkillArt,
};

/** The picture for one page. All of it is decoration; the page text says the same. */
export function WhatsNewArt({ id }: { id: ArtId }) {
  const Art = ARTS[id];
  return <Art />;
}
