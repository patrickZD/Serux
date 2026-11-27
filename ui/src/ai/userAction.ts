// What the person answered to a `request_user_action` card (DESIGN.md 4.9.2,
// mockup figure 15). Pure. The backend's own result is the record, so a resumed
// conversation shows the same row without keeping anything else.

/** The mark the backend writes for "the person added nothing". */
const NOTHING = "（没有补充）";
const STATUS = "状态：";
const REPLY = "\n用户回复：";

export interface UserReply {
  done: boolean;
  /** What the person typed; empty when they added nothing. */
  text: string;
}

/** The answer read out of the result text, or null for a result that is not one. */
export function userReplyOf(result: string | undefined): UserReply | null {
  if (result === undefined || !result.startsWith(STATUS)) {
    return null;
  }
  const at = result.indexOf(REPLY);
  if (at < 0) {
    return null;
  }
  const status = result.slice(STATUS.length, at).trim();
  if (status !== "done" && status !== "declined") {
    return null;
  }
  const text = result.slice(at + REPLY.length);
  return { done: status === "done", text: text === NOTHING ? "" : text };
}
