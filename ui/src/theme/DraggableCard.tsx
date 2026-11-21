import type { HTMLAttributes } from "react";

import { useDraggable } from "./useDraggable";

/**
 * A small dialog card with no header, such as a delete confirmation, that is
 * moved by holding anywhere on it except its buttons (DESIGN.md 3.1.12). It
 * starts in its usual place each time it opens.
 */
export function DraggableCard({ children, ...rest }: HTMLAttributes<HTMLDivElement>) {
  const drag = useDraggable();
  return (
    <div {...rest} ref={drag.cardRef} style={drag.cardStyle} {...drag.handleProps}>
      {children}
    </div>
  );
}
