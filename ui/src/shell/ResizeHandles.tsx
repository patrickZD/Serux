import "./shell.css";

import type { ResizeDirection, WindowApi } from "./windowApi";

const HANDLES: ReadonlyArray<[ResizeDirection, string]> = [
  ["North", "srx-rz--edge-n"],
  ["South", "srx-rz--edge-s"],
  ["East", "srx-rz--edge-e"],
  ["West", "srx-rz--edge-w"],
  ["NorthWest", "srx-rz--corner-nw"],
  ["NorthEast", "srx-rz--corner-ne"],
  ["SouthWest", "srx-rz--corner-sw"],
  ["SouthEast", "srx-rz--corner-se"],
];

/**
 * Invisible hit areas on the window edge: 4 px along the sides and 8 by 8 at the
 * corners (ADR-0028). Without the system frame there is nothing else to grab.
 * A press hands the resize to the system.
 */
export function ResizeHandles({ api }: { api: WindowApi }) {
  return (
    <>
      {HANDLES.map(([direction, cls]) => (
        <div
          key={direction}
          data-resize={direction}
          className={`srx-rz ${cls.includes("corner") ? "srx-rz--corner " : ""}${cls}`}
          onMouseDown={(e) => {
            if (e.button === 0) {
              api.startResizeDragging(direction).catch(() => {});
            }
          }}
        />
      ))}
    </>
  );
}
