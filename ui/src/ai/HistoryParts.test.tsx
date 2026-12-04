import { cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { ConfirmDialog, EndpointChoice } from "./HistoryParts";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

// DESIGN.md 3.1.12: dialogs are centred in the window. The backdrop centres only with
// the modifier, so a dialog that leaves it out hangs off the top (maintainer 2026-12-04,
// the delete-conversation card).
describe("conversation dialogs are centred", () => {
  it("centres the delete confirmation", () => {
    const { getByRole } = render(
      <ConfirmDialog
        title="Delete this conversation?"
        subject="Why is the board's display black"
        note="It is deleted from this computer. This cannot be undone."
        confirm="Delete"
        busy={false}
        onConfirm={() => {}}
        onCancel={() => {}}
      />,
    );

    const card = getByRole("alertdialog");
    expect(card.closest(".srx-dialog-backdrop--center")).not.toBeNull();
  });

  it("centres the endpoint choice", () => {
    const { getByRole } = render(
      <EndpointChoice
        title="Pick an endpoint"
        body="The conversation's endpoint is gone."
        endpoints={[]}
        onPick={vi.fn()}
        onCancel={() => {}}
      />,
    );

    const card = getByRole("dialog");
    expect(card.closest(".srx-dialog-backdrop--center")).not.toBeNull();
  });
});
