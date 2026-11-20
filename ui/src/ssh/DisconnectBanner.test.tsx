import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { DisconnectBanner } from "./DisconnectBanner";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

describe("DisconnectBanner (AC-59)", () => {
  it("says the connection was lost and gives the reason", () => {
    render(<DisconnectBanner reason="the server did not answer in time" onReconnect={vi.fn()} />);

    expect(screen.getByText("Connection lost")).toBeTruthy();
    expect(screen.getByText("Reason: the server did not answer in time")).toBeTruthy();
  });

  it("works without a reason", () => {
    render(<DisconnectBanner reason={null} onReconnect={vi.fn()} />);

    expect(screen.getByText("Connection lost")).toBeTruthy();
    expect(screen.queryByText(/^Reason:/)).toBeNull();
  });

  it("is announced to assistive technology without taking the focus", () => {
    render(<DisconnectBanner reason={null} onReconnect={vi.fn()} />);

    expect(screen.getByRole("status")).toBeTruthy();
    expect(document.activeElement).toBe(document.body);
  });

  it("reconnects only when the person presses the button", () => {
    const onReconnect = vi.fn(() => Promise.resolve());
    render(<DisconnectBanner reason={null} onReconnect={onReconnect} />);

    expect(onReconnect).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));

    expect(onReconnect).toHaveBeenCalledTimes(1);
  });

  it("is disabled while a reconnect runs, so two clicks dial once", async () => {
    let finish: () => void = () => {};
    const onReconnect = vi.fn(() => new Promise<void>((done) => (finish = done)));
    render(<DisconnectBanner reason={null} onReconnect={onReconnect} />);
    const button = screen.getByRole("button", { name: "Reconnect" });

    fireEvent.click(button);
    fireEvent.click(button);

    expect(onReconnect).toHaveBeenCalledTimes(1);
    expect((button as HTMLButtonElement).disabled).toBe(true);
    finish();
    await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
  });

  it("shows why a reconnect failed and allows another try", async () => {
    const onReconnect = vi
      .fn<() => Promise<void>>()
      .mockRejectedValueOnce({ kind: "authFailed", message: "the server refused the credentials" })
      .mockResolvedValueOnce(undefined);
    render(<DisconnectBanner reason={null} onReconnect={onReconnect} />);

    fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));

    await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
    expect(screen.getByRole("alert").textContent).toContain("The server refused this credential.");
    fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));
    await waitFor(() => expect(onReconnect).toHaveBeenCalledTimes(2));
  });

  it("says in words that the network settings refused a reconnect", async () => {
    const onReconnect = vi
      .fn<() => Promise<void>>()
      .mockRejectedValueOnce({ kind: "notPermitted", message: "refused" });
    render(<DisconnectBanner reason={null} onReconnect={onReconnect} />);

    fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));

    await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
    expect(screen.getByRole("alert").textContent).toBe(
      "The network settings do not allow connecting to this address.",
    );
  });

  it("clears the old error as soon as another try starts", async () => {
    let finish: () => void = () => {};
    const onReconnect = vi
      .fn<() => Promise<void>>()
      .mockRejectedValueOnce({ kind: "unreachable", message: "refused" })
      .mockImplementationOnce(() => new Promise<void>((done) => (finish = done)));
    render(<DisconnectBanner reason={null} onReconnect={onReconnect} />);

    fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));
    await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));

    // While the second try runs, the first one's complaint must not stay up.
    expect(screen.queryByRole("alert")).toBeNull();
    finish();
    await waitFor(() => expect(onReconnect).toHaveBeenCalledTimes(2));
  });

  it("dials once even when two clicks land before the page redraws", () => {
    // `disabled` only takes effect after React redraws, so it cannot be what
    // stops two clicks in the same tick; the in-flight flag has to.
    const onReconnect = vi.fn(() => new Promise<void>(() => {}));
    render(<DisconnectBanner reason={null} onReconnect={onReconnect} />);
    const button = screen.getByRole("button", { name: "Reconnect" });

    button.click();
    button.click();

    expect(onReconnect).toHaveBeenCalledTimes(1);
  });

  it("does not show an error for a reconnect the person cancelled", async () => {
    const onReconnect = vi.fn(() => Promise.reject({ kind: "cancelled", message: "cancelled" }));
    render(<DisconnectBanner reason={null} onReconnect={onReconnect} />);

    fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));

    await waitFor(() => expect(onReconnect).toHaveBeenCalled());
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("shows the reason as text, never as markup (RL-15)", () => {
    const evil = '<img src=x onerror="alert(1)">';
    const { container } = render(<DisconnectBanner reason={evil} onReconnect={vi.fn()} />);

    expect(container.querySelector("img")).toBeNull();
    expect(container.textContent).toContain(evil);
  });
});
