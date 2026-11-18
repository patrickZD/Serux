import "./dialog.css";

import type { SelectHTMLAttributes } from "react";

/**
 * A native `<select>` with the app's own arrow. The element underneath is a
 * real select, so keyboard use, the option list and screen readers behave as
 * usual; only the arrow is drawn here, in the theme's muted color.
 */
export function Select({
  className,
  auto = false,
  children,
  ...rest
}: SelectHTMLAttributes<HTMLSelectElement> & { auto?: boolean }) {
  return (
    <span className={auto ? "srx-select srx-select--auto" : "srx-select"}>
      <select className={className} {...rest}>
        {children}
      </select>
    </span>
  );
}
