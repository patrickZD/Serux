import { useCallback, useEffect, useRef, useState } from "react";

import type { Answer, Prompt } from "./api";
import { HostKeyPrompt } from "./HostKeyPrompt";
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
 */
export function PromptHost({
  listen,
  answer,
}: {
  listen: (handler: (prompt: Prompt) => void) => Promise<() => void>;
  answer: (answer: Answer) => Promise<void>;
}) {
  const [queue, setQueue] = useState<Prompt[]>([]);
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

  const current = queue[0];
  if (current === undefined) {
    return null;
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
