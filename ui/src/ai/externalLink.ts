// Which links may open, and which need a question first (DESIGN.md 4.9.15,
// ADR-0047). The Rust command `open_external_url` repeats the refusal rules and
// is the authority; this copy lets a refused link be drawn as text up front.

export const MAX_URL_LEN = 2048;

export type LinkCheck = { ok: true; href: string; host: string } | { ok: false };

const REFUSED: LinkCheck = { ok: false };
// Whitespace, C0 controls and DEL anywhere in the text. A backslash is read as
// a slash by browsers, which can hide the real host, so it is refused too.
const FORBIDDEN_CHARS = /[\s\u0000-\u001f\u007f\\]/;

/** The normalized URL and host to show and open, or a refusal. */
export function checkExternalUrl(raw: string): LinkCheck {
  if (raw.length > MAX_URL_LEN || FORBIDDEN_CHARS.test(raw)) {
    return REFUSED;
  }
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return REFUSED;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") {
    return REFUSED;
  }
  if (url.username !== "" || url.password !== "") {
    return REFUSED;
  }
  if (url.href.length > MAX_URL_LEN || isInternalHost(url.hostname)) {
    return REFUSED;
  }
  return { ok: true, href: url.href, host: url.hostname };
}

function isInternalHost(hostname: string): boolean {
  const host = hostname.toLowerCase().replace(/\.$/, "");
  if (host === "" || host === "localhost" || host.endsWith(".localhost")) {
    return true;
  }
  if (host.startsWith("[")) {
    return isInternalV6(host.slice(1, -1));
  }
  const quad = host.split(".").map(Number);
  const isQuad = quad.length === 4 && host.split(".").every((p) => /^\d{1,3}$/.test(p));
  return isQuad && isInternalV4(quad);
}

function isInternalV4([a = 0, b = 0]: number[]): boolean {
  return (
    a === 0 ||
    a === 10 ||
    a === 127 ||
    (a === 169 && b === 254) ||
    (a === 172 && b >= 16 && b <= 31) ||
    (a === 192 && b === 168) ||
    a === 255
  );
}

/** `address` is the normalized text of an IPv6 literal without brackets. */
function isInternalV6(address: string): boolean {
  const segments = expandV6(address);
  if (segments === null) {
    return true;
  }
  const [first = 0] = segments;
  const mapped = segments.slice(0, 5).every((s) => s === 0) && segments[5] === 0xffff;
  if (mapped) {
    const hi = segments[6] ?? 0;
    return isInternalV4([hi >> 8, hi & 0xff]);
  }
  const unspecifiedOrLoopback = segments.slice(0, 7).every((s) => s === 0) && (segments[7] ?? 0) <= 1;
  // fc00::/7 unique local, fe80::/10 link local.
  return unspecifiedOrLoopback || (first & 0xfe00) === 0xfc00 || (first & 0xffc0) === 0xfe80;
}

function expandV6(address: string): number[] | null {
  const halves = address.split("::");
  if (halves.length > 2) {
    return null;
  }
  const parse = (part: string | undefined) => (part === undefined || part === "" ? [] : part.split(":").map((p) => parseInt(p, 16)));
  const head = parse(halves[0]);
  const tail = halves.length === 2 ? parse(halves[1]) : [];
  const fill = halves.length === 2 ? 8 - head.length - tail.length : 0;
  const all = [...head, ...Array<number>(Math.max(fill, 0)).fill(0), ...tail];
  return all.length === 8 && all.every((n) => Number.isInteger(n)) ? all : null;
}

/**
 * Whether a click on a link to `host` asks first. A host from this
 * conversation's search sources or the person's allowed domains opens at
 * once; any other host, which a model may have written itself, asks.
 */
export function needsConfirm(host: string, trustedHosts: ReadonlySet<string>, allowedDomains: readonly string[]): boolean {
  const name = host.toLowerCase();
  if (trustedHosts.has(name)) {
    return false;
  }
  return !allowedDomains.some((d) => {
    const domain = d.toLowerCase();
    return name === domain || name.endsWith(`.${domain}`);
  });
}
