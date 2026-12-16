/**
 * What the cards of the two web tools say (DESIGN.md 4.9.14, "卡片"). The
 * backend's one-line summaries and fixed failure texts are read here into
 * numbers and codes, so the card's words come from the language files (RL-19).
 * A rust test keeps the list of failure texts below equal to the backend's.
 */

export const WEB_TOOLS = ["web_search", "web_fetch"] as const;

export function isWebTool(name: string): boolean {
  return (WEB_TOOLS as readonly string[]).includes(name);
}

/**
 * The fixed failure texts of the web tools and the key of the words for each
 * (`ai.web.error.<key>`). Exact text, as the backend writes it.
 */
export const WEB_ERROR_TEXTS: ReadonlyArray<readonly [string, string]> = [
  ["没有已启用的联网搜索服务，联网工具不可用。请在设置里添加并启用。", "disabled"],
  ["网络策略不允许访问这个目标，没有发出请求。", "notAllowed"],
  ["目标是本机或内网地址，不能读取。", "private"],
  ["域名解析到了本机或内网地址，不能读取。请检查是否开着代理。", "privateResolved"],
  ["地址无效：只能读取不含用户名和密码的 http 或 https 地址。", "invalid"],
  ["用户拒绝了这次联网，本回合不再询问。请基于已有信息回答。", "userDenied"],
  ["本回合的联网次数已用完。请基于已读到的内容给出结论。", "quota"],
  ["本回合的读取额度已用完。请基于已读到的内容给出结论，或请用户缩小范围、新开对话。", "quota"],
  ["查询或地址脱敏后没有剩下足够的内容，没有发出请求。请换一种不含本地信息的说法。", "redacted"],
  ["脱敏失败，没有发出请求。", "redactorFailed"],
  ["脱敏失败，内容未返回。", "redactorFailed"],
  ["审计记录写不进去，没有发出请求。", "auditFailed"],
  ["搜索服务拒绝了密钥，没有结果。请检查设置里的密钥。", "auth"],
  ["搜索服务繁忙或限流，重试后仍失败。", "rateLimited"],
  ["联网请求超时，没有结果。", "timeout"],
  ["联网请求没有成功：连接失败或对方没有给出可用的回答。", "unreachable"],
  ["这个页面的内容类型或编码不支持读取（只读文本和 UTF-8）。", "unsupported"],
  ["网站返回了错误状态，没有可返回的内容。", "httpStatus"],
  ["已停止，没有发出请求。", "stopped"],
  ["已被用户停止，未执行", "stopped"],
  // Words of builds before 2026-11-29, still in stored conversations.
  ["没有已启用的联网搜索服务，联网工具不可用。请 FAE 在设置里添加并启用。", "disabled"],
  ["域名解析到了本机或内网地址，不能读取。请 FAE 检查是否开着代理。", "privateResolved"],
  ["搜索服务拒绝了密钥，没有结果。请 FAE 检查设置里的密钥。", "auth"],
];

/** The key of the words for a failed call, from its summary or result. */
export function webErrorKey(...texts: ReadonlyArray<string | undefined>): string {
  for (const text of texts) {
    const hit = WEB_ERROR_TEXTS.find(([known]) => known === text);
    if (hit !== undefined) {
      return hit[1];
    }
  }
  return "other";
}

function field(input: string, name: string): string | null {
  try {
    const parsed: unknown = JSON.parse(input);
    if (typeof parsed === "object" && parsed !== null && name in parsed) {
      const value = (parsed as Record<string, unknown>)[name];
      return typeof value === "string" && value.trim() !== "" ? value : null;
    }
  } catch {
    // Still streaming in, or not JSON: nothing to show yet.
  }
  return null;
}

/** The words the model searched for, as it wrote them. */
export function searchQuery(input: string): string | null {
  return field(input, "query");
}

/** The site a page read is about: the host of the address, or the text if it is not one. */
export function fetchHost(input: string): string | null {
  const url = field(input, "url");
  if (url === null) {
    return null;
  }
  try {
    return new URL(url).hostname || url;
  } catch {
    return url;
  }
}

/** "<count> 条结果 · <service>", as `web_search` writes it. */
export function parseSearchSummary(summary: string): { count: number; service: string | null } | null {
  const m = /^(\d+) 条结果(?: · (.+))?$/.exec(summary);
  return m === null ? null : { count: Number(m[1]), service: m[2] ?? null };
}

/** "<count> 字符" with optional "已截断" and "下载已截断" tails, as `web_fetch` writes it. */
export function parseFetchSummary(summary: string): { count: number; cut: boolean } | null {
  const m = /^(\d+) 字符/.exec(summary);
  return m === null ? null : { count: Number(m[1]), cut: summary.includes("已截断") };
}

export interface SearchHit {
  host: string;
  title: string;
}

/** The numbered entries of a search result: "N. title" then the address on the next line. */
export function searchHits(result: string): SearchHit[] {
  const hits: SearchHit[] = [];
  const entry = /^\d+\. (.*)\n[ \t]+(https?:\/\/\S+)/gm;
  for (const m of result.matchAll(entry)) {
    let host = m[2] ?? "";
    try {
      host = new URL(host).hostname || host;
    } catch {
      // Keep the text as it is.
    }
    hits.push({ host, title: m[1] ?? "" });
  }
  return hits;
}
