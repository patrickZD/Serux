import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { ConsentDialog, type NeedConsent } from "./ConsentDialog";

const { api } = vi.hoisted(() => ({ api: { answerConsent: vi.fn() } }));
vi.mock("../device/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../device/api")>()),
  answerConsent: api.answerConsent,
}));

const need: NeedConsent = {
  requestId: "consent-1",
  deviceId: "thor-a",
  endpointId: "cloud-1",
  endpointName: "Cloud One",
  preview: { text: "show version\nPASSWORD=<REDACTED:sensitive_key>", bytes: 46, truncated: false },
};

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  api.answerConsent.mockReset();
  api.answerConsent.mockResolvedValue("send");
});

afterEach(() => cleanup());

describe("ConsentDialog", () => {
  it("says the data leaves this computer and the customer must agree", () => {
    render(<ConsentDialog need={need} onDone={() => {}} />);

    const dialog = screen.getByRole("alertdialog");
    expect(dialog.textContent).toContain("Cloud One");
    expect(dialog.textContent).toMatch(/leaves this computer/i);
    expect(dialog.textContent).toMatch(/customer agrees/i);
  });

  it("names the device the question was asked for, or nothing without one", () => {
    const { rerender } = render(<ConsentDialog need={need} deviceName="Thor A" onDone={() => {}} />);
    expect(screen.getByRole("alertdialog").textContent).toContain("Device Thor A");

    rerender(<ConsentDialog need={{ ...need, deviceId: null }} onDone={() => {}} />);
    expect(screen.getByRole("alertdialog").textContent).not.toContain("Device");
  });

  it("hides the preview until asked, then shows the redacted text and the byte count", () => {
    render(<ConsentDialog need={need} onDone={() => {}} />);
    expect(screen.queryByText(/REDACTED/)).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "View what will be sent" }));

    expect(screen.getByText(/PASSWORD=<REDACTED:sensitive_key>/)).toBeTruthy();
    expect(screen.getByText("46 bytes")).toBeTruthy();
  });

  it("explains a cut preview and shows the size of the whole", () => {
    const cut = { ...need, preview: { text: "head\n...\ntail", bytes: 9000, truncated: true } };
    render(<ConsentDialog need={cut} onDone={() => {}} />);

    fireEvent.click(screen.getByRole("button", { name: "View what will be sent" }));

    expect(screen.getByText(/first and last part/i)).toBeTruthy();
    expect(screen.getByText(/9000 bytes/)).toBeTruthy();
  });

  it("shows the preview as text, never as markup", () => {
    const evil = { ...need, preview: { text: "<img src=x onerror=alert(1)>", bytes: 28, truncated: false } };
    const { container } = render(<ConsentDialog need={evil} onDone={() => {}} />);

    fireEvent.click(screen.getByRole("button", { name: "View what will be sent" }));

    expect(container.querySelector("img")).toBeNull();
  });

  it("agreeing answers allow for this device and endpoint", async () => {
    const onDone = vi.fn();
    render(<ConsentDialog need={need} onDone={onDone} />);

    fireEvent.click(screen.getByRole("button", { name: "The customer agrees, send" }));

    await waitFor(() => expect(onDone).toHaveBeenCalledWith("send"));
    // Only the request id and the decision: the backend knows the device (F-DEV-07).
    expect(api.answerConsent.mock.calls).toEqual([["consent-1", true]]);
  });

  it("refusing answers deny", async () => {
    api.answerConsent.mockResolvedValue("declined");
    const onDone = vi.fn();
    render(<ConsentDialog need={need} onDone={onDone} />);

    fireEvent.click(screen.getByRole("button", { name: "Do not send" }));

    await waitFor(() => expect(onDone).toHaveBeenCalledWith("declined"));
    expect(api.answerConsent.mock.calls).toEqual([["consent-1", false]]);
  });

  it("stays open and shows the reason when the answer cannot be saved", async () => {
    api.answerConsent.mockRejectedValue(new Error("the audit record could not be written"));
    const onDone = vi.fn();
    render(<ConsentDialog need={need} onDone={onDone} />);

    fireEvent.click(screen.getByRole("button", { name: "The customer agrees, send" }));

    expect((await screen.findByRole("alert")).textContent).toContain("audit record");
    expect(onDone).not.toHaveBeenCalled();
  });

  it("does not send an answer twice while one is running", async () => {
    let finish: (v: string) => void = () => {};
    api.answerConsent.mockImplementation(() => new Promise((r) => (finish = r)));
    render(<ConsentDialog need={need} onDone={() => {}} />);
    const agree = screen.getByRole("button", { name: "The customer agrees, send" });

    fireEvent.click(agree);
    fireEvent.click(agree);

    expect(api.answerConsent).toHaveBeenCalledTimes(1);
    finish("send");
  });
});
