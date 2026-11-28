import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { ModePill } from "./ModePill";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "zh");
  await initI18n({ navigatorLanguages: ["zh-CN"] });
});
afterEach(cleanup);

// Figure 5 `.pmode`: the three modes as one pill in the title row of the AI panel, the
// current one lit in its own colour. The toolstrip's permission button is the same setting.
describe("ModePill", () => {
  it("shows the three modes in order, with the current one pressed", () => {
    render(<ModePill mode="ask" onPick={() => {}} />);
    const names = screen.getAllByRole("radio").map((r) => r.textContent);
    expect(names).toEqual(["只读", "单次确认", "自动"]);
    expect(screen.getByRole("radio", { name: "单次确认" }).getAttribute("aria-checked")).toBe("true");
    expect(screen.getByRole("radio", { name: "只读" }).getAttribute("aria-checked")).toBe("false");
  });

  it("gives each mode its own marker, so the colour is read from the mode and not from the position", () => {
    render(<ModePill mode="observe" onPick={() => {}} />);
    expect(screen.getByRole("radio", { name: "只读" }).getAttribute("data-mode")).toBe("observe");
    expect(screen.getByRole("radio", { name: "自动" }).getAttribute("data-mode")).toBe("auto");
  });

  it("picks another mode on a click, and does nothing for the current one", () => {
    const onPick = vi.fn();
    render(<ModePill mode="ask" onPick={onPick} />);
    fireEvent.click(screen.getByRole("radio", { name: "单次确认" }));
    expect(onPick).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("radio", { name: "自动" }));
    expect(onPick).toHaveBeenCalledWith("auto");
  });

  it("says what the mode decides, as the figure's tooltip does", () => {
    render(<ModePill mode="observe" onPick={() => {}} />);
    expect(screen.getByRole("radiogroup").getAttribute("title")).toBe("权限模式 · 决定 AI 是否可以直接向设备发字节");
  });
});
