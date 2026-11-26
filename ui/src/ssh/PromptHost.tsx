import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { asFailure, type Answer, type Prompt } from "./api";
import { HostKeyPrompt } from "./HostKeyPrompt";
import { SavePasswordPrompt } from "./SavePasswordPrompt";
import { SaveLoginPrompt } from "./SaveLoginPrompt";
import { LoginInput } from "./LoginInput";
import { SecureInput } from "./SecureInput";

/**
 * Puts the backend's questions in front of the person, one at a time, and sends
 * back what they answer (DESIGN.md 4.14.2). Without this the backend waits for
 * an answer nobody can give: an SSH connection stops at the host key question.
 *
 * A question is answered once. A question that arrives twice is shown once. A
 * second question waits until the first is answered. If delivering an answer
 * fails, the backend has already given up on that question (the connection was
 * closed, say), so the dialog goes away regardless; leaving it up would ask the
 * person something nobody is waiting for.
 *
 * The typed secret passes through here only as the argument of `answer` and is
 * never kept in state (RL-03).
 *
 * The offer to save a password (ADR-0050) is one more question. It is the only
 * one whose failure the person needs to hear about: the password was not
 * saved, so they will be asked again. That is said in their language; the
 * backend's text is never shown.
 */
export function PromptHost({
  listen,
  answer,
  onTurnOffSaveOffer,
}: {
  listen: (handler: (prompt: Prompt) => void) => Promise<() => void>;
  answer: (answer: Answer) => Promise<void>;
  /** Stores `ssh.offer_save_password = false`. A failure is not shown. */
  onTurnOffSaveOffer?: () => Promise<void> | void;
}) {
  const { t } = useTranslation();
  const [queue, setQueue] = useState<Prompt[]>([]);
  const [notice, setNotice] = useState<string | null>(null);
  const listenRef = useRef(listen);
  listenRef.current = listen;

  useEffect(() => {
    let alive = true;
    let stop: (() => void) | null = null;
    void listenRef
      .current((prompt) => {
        setQueue((q) => (q.some((p) => p.promptId === prompt.promptId) ? q : [...q, prompt]));
      })
      .then((unlisten) => {
        if (alive) {
          stop = unlisten;
        } else {
          unlisten();
        }
      });
    return () => {
      alive = false;
      stop?.();
    };
  }, []);

  const finish = useCallback(
    async (promptId: string, reply: Answer) => {
      // The dialog goes first, so a slow or failed delivery cannot leave a
      // question on screen that has already been answered.
      setQueue((q) => q.filter((p) => p.promptId !== promptId));
      try {
        await answer(reply);
      } catch {
        // The backend no longer waits for it; there is nothing left to do.
      }
    },
    [answer],
  );

  const decideSave = useCallback(
    async (promptId: string, save: boolean, dontAsk: boolean) => {
      setQueue((q) => q.filter((p) => p.promptId !== promptId));
      if (dontAsk) {
        void Promise.resolve(onTurnOffSaveOffer?.()).catch(() => undefined);
      }
      try {
        await answer({ promptId, save });
      } catch (reason) {
        // Only a save that did not work is the person's business; an offer that
        // is gone (the connection closed) has nothing left to say.
        if (asFailure(reason).kind === "saveFailed") {
          setNotice(t("sshSave.failed"));
        }
      }
    },
    [answer, onTurnOffSaveOffer, t],
  );

  const shown = notice === null ? null : (
    <div role="alert" className="srx-nf__notice srx-ssh__toast">
      <div className="srx-nf__notice-d">{notice}</div>
      <button type="button" className="srx-nf__x" aria-label={t("app.close")} onClick={() => setNotice(null)}>
        <Icon name="close" size={14} />
      </button>
    </div>
  );

  const current = queue[0];
  if (current === undefined) {
    return shown;
  }
  if (current.kind === "savePassword") {
    return (
      <>
        {shown}
        <SavePasswordPrompt
          key={current.promptId}
          prompt={current}
          onDecide={(save, dontAsk) => void decideSave(current.promptId, save, dontAsk)}
        />
      </>
    );
  }
  if (current.kind === "saveLogin") {
    return (
      <>
        {shown}
        <SaveLoginPrompt
          key={current.promptId}
          user={current.user}
          onDecide={(save) => void decideSave(current.promptId, save, false)}
        />
      </>
    );
  }
  if (current.kind === "loginCredentials") {
    return (
      <LoginInput
        key={current.promptId}
        onSubmit={(user, secret) => finish(current.promptId, { promptId: current.promptId, user, secret })}
        onCancel={() => void finish(current.promptId, { promptId: current.promptId, cancel: true })}
      />
    );
  }
  if (current.kind === "hostKey") {
    return (
      <HostKeyPrompt
        key={current.promptId}
        prompt={current}
        onDecide={(decision) => void finish(current.promptId, { promptId: current.promptId, decision })}
      />
    );
  }
  return (
    <SecureInput
      key={current.promptId}
      label={current.label}
      onSubmit={(secret) => finish(current.promptId, { promptId: current.promptId, secret })}
      onCancel={() => void finish(current.promptId, { promptId: current.promptId, cancel: true })}
    />
  );
}
