import { useEffect, useState } from "react";

import { DevicePanel } from "../device/DevicePanel";
import { applyTheme, type ResolvedTheme } from "../theme/useTheme";

// Development preview of the device screens (mockup figure 6). The backend is a
// fake that answers from memory, see fakeBackend.ts. `#devices?theme=light`
// opens it in the light theme.
export function DevicePreview() {
  const [theme] = useState<ResolvedTheme>(
    window.location.hash.includes("theme=light") ? "light" : "dark",
  );
  useEffect(() => {
    applyTheme(theme);
    document.body.style.background = "var(--srx-bg-base)";
    document.body.style.color = "var(--srx-fg-primary)";
    document.body.style.margin = "0";
    document.body.style.fontFamily =
      '"Segoe UI", "Microsoft YaHei", system-ui, sans-serif';
  }, [theme]);
  // `#devices?open=new` or `?open=tags` jumps to a state for screenshots.
  useEffect(() => {
    const open = window.location.hash.match(/open=(new|tags|picker|picked)/)?.[1];
    if (open === undefined) {
      return;
    }
    const labels: Record<string, string> = {
      new: "新建设备",
      tags: "标签",
      picker: "新建设备",
    };
    const click = (text: string) =>
      [...document.querySelectorAll("button")]
        .find((b) => b.textContent?.trim() === text)
        ?.click();
    setTimeout(() => {
      click(labels[open] ?? "");
      if (open === "picker") {
        setTimeout(() => click("+ 添加标签"), 300);
      }
      if (open === "picked") {
        setTimeout(() => click("+ 添加标签"), 300);
        setTimeout(() => (document.querySelector('[role="option"]') as HTMLElement | null)?.click(), 700);
      }
    }, 400);
  }, []);
  return <DevicePanel />;
}
