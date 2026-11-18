import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { PermissionHint } from "./PermissionHint";

const { api } = vi.hoisted(() => ({ api: { permissionHint: vi.fn() } }));

vi.mock("./api", async (importOriginal) => {
  const real = await importOriginal<typeof import("./api")>();
  return { ...real, ...api };
});

const writeText = vi.fn();

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  api.permissionHint.mockReset();
  writeText.mockReset();
  writeText.mockResolvedValue(undefined);
  Object.assign(navigator, { clipboard: { writeText } });
});

afterEach(() => cleanup());

const linuxHint = { command: "sudo usermod -aG dialout patrick", needsRelogin: true };

describe("PermissionHint", () => {
  it("shows the command and says a new login is needed", async () => {
    api.permissionHint.mockResolvedValue(linuxHint);
    render(<PermissionHint />);

    expect(await screen.findByText("sudo usermod -aG dialout patrick")).toBeTruthy();
    expect(screen.getByText(/log out and back in/i)).toBeTruthy();
  });

  it("shows nothing on a system that has no such hint", async () => {
    api.permissionHint.mockResolvedValue(null);
    const { container } = render(<PermissionHint />);

    await waitFor(() => expect(api.permissionHint).toHaveBeenCalled());
    expect(container.textContent).toBe("");
  });

  it("shows nothing when the hint cannot be fetched", async () => {
    api.permissionHint.mockRejectedValue(new Error("gone"));
    const { container } = render(<PermissionHint />);

    await waitFor(() => expect(api.permissionHint).toHaveBeenCalled());
    expect(container.textContent).toBe("");
  });

  it("copies exactly the command", async () => {
    api.permissionHint.mockResolvedValue(linuxHint);
    render(<PermissionHint />);

    fireEvent.click(await screen.findByRole("button", { name: "Copy command" }));

    await waitFor(() => expect(writeText).toHaveBeenCalledWith("sudo usermod -aG dialout patrick"));
  });

  it("confirms the copy", async () => {
    api.permissionHint.mockResolvedValue(linuxHint);
    render(<PermissionHint />);

    fireEvent.click(await screen.findByRole("button", { name: "Copy command" }));

    expect(await screen.findByText("Copied")).toBeTruthy();
  });

  it("says so when the clipboard refuses, instead of claiming it copied", async () => {
    api.permissionHint.mockResolvedValue(linuxHint);
    writeText.mockRejectedValue(new Error("denied"));
    render(<PermissionHint />);

    fireEvent.click(await screen.findByRole("button", { name: "Copy command" }));

    expect(await screen.findByText("Copy failed. Select the command and copy it by hand.")).toBeTruthy();
    expect(screen.queryByText("Copied")).toBeNull();
  });

  it("renders the command as text, never as markup", async () => {
    api.permissionHint.mockResolvedValue({ command: "<img src=x onerror=alert(1)>", needsRelogin: true });
    render(<PermissionHint />);

    expect(await screen.findByText("<img src=x onerror=alert(1)>")).toBeTruthy();
    expect(document.querySelector("img")).toBeNull();
  });

  it("leaves out the login note when none is needed", async () => {
    api.permissionHint.mockResolvedValue({ command: "x", needsRelogin: false });
    render(<PermissionHint />);

    await screen.findByText("x");
    expect(screen.queryByText(/log out and back in/i)).toBeNull();
  });
});
