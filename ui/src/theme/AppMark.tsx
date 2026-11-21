import { useId } from "react";

/**
 * The app icon (mockup figure 1, docs/mockups/icons/serux-app-icon.svg), drawn
 * inline so it needs no image request and no CSP allowance. Its gradients are
 * brand colours that belong to the icon, not to a theme: `--srx-brand-*` in
 * tokens.css, the same in both themes. Gradient ids are made per instance:
 * the title bar and the welcome page each draw one.
 */
export function AppMark({ size = 18 }: { size?: number }) {
  const ids = useId();
  const bg = `${ids}-bg`;
  const stroke = `${ids}-stroke`;
  return (
    <svg width={size} height={size} viewBox="0 0 256 256" aria-hidden="true" focusable="false" data-app-mark="">
      <defs>
        <linearGradient id={bg} x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" style={{ stopColor: "var(--srx-brand-bg-from)" }} />
          <stop offset="100%" style={{ stopColor: "var(--srx-brand-bg-to)" }} />
        </linearGradient>
        <linearGradient id={stroke} x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" style={{ stopColor: "var(--srx-brand-stroke-from)" }} />
          <stop offset="100%" style={{ stopColor: "var(--srx-brand-stroke-to)" }} />
        </linearGradient>
      </defs>
      <rect x="8" y="8" width="240" height="240" rx="52" fill={`url(#${bg})`} />
      <rect x="8" y="8" width="240" height="240" rx="52" fill="none" stroke={`url(#${stroke})`} strokeWidth="2" opacity=".45" />
      <circle cx="202" cy="54" r="10" style={{ fill: "var(--srx-brand-dot)" }} />
      <path d="M154,102 A68,68 0 0 1 202,54" fill="none" style={{ stroke: "var(--srx-brand-accent)" }} strokeWidth="3" strokeLinecap="round" opacity=".85" />
      <path d="M130,122 A96,96 0 0 1 202,50" fill="none" style={{ stroke: "var(--srx-brand-accent)" }} strokeWidth="2" strokeLinecap="round" opacity=".55" />
      <path d="M72,96 L120,128 L72,160" fill="none" stroke={`url(#${stroke})`} strokeWidth="18" strokeLinecap="round" strokeLinejoin="round" />
      <rect x="140" y="148" width="54" height="16" rx="3" fill={`url(#${stroke})`} />
    </svg>
  );
}
