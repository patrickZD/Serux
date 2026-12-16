import "../theme/dialog.css";
import "./device.css";

import { useTranslation } from "react-i18next";

import { useDraggable } from "../theme/useDraggable";
import { DevicePanel } from "./DevicePanel";

/**
 * The device manager as a window (AC-183, DESIGN.md 3.7): centered over a
 * backdrop like New session and Settings, moved by its header, closed by
 * Escape. The terminals and the AI panel stay as they are behind it.
 */
export function DeviceModal({
  startNew,
  onClose,
}: {
  startNew: boolean;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const drag = useDraggable<HTMLDivElement>();
  return (
    <div className="srx-dialog-backdrop srx-dialog-backdrop--center">
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t("device.managerTitle")}
        className="srx-nf srx-devmodal"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={(e) => {
          // The page inside closes itself on Escape and marks the key used; this is for the rest.
          if (e.key === "Escape" && !e.defaultPrevented) {
            e.preventDefault();
            onClose();
          }
        }}
      >
        <DevicePanel startNew={startNew} onClose={onClose} handleProps={drag.handleProps} />
      </div>
    </div>
  );
}
