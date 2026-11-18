import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { NewSerialDialog } from "./NewSerialDialog";
import type { PortView } from "./api";

const { api } = vi.hoisted(() => ({ api: { listPorts: vi.fn() } }));

vi.mock("./api", async (importOriginal) => {
  const real = await importOriginal<typeof import("./api")>();
  return { ...real, ...api };
});

const ports: PortView[] = [
  { name: "COM3", description: "", vidPid: null, serialNumber: null },
  { name: "COM5", description: "USB-SERIAL CH340", vidPid: "1A86:7523", serialNumber: "A50285BI" },
];

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  api.listPorts.mockReset();
  api.listPorts.mockResolvedValue(ports);
});

afterEach(() => cleanup());

async function open(
  onSubmit = vi.fn().mockResolvedValue(undefined),
  onCancel = vi.fn(),
) {
  render(<NewSerialDialog onSubmit={onSubmit} onCancel={onCancel} />);
  await screen.findByText("COM5");
  return { onSubmit, onCancel };
}

describe("NewSerialDialog", () => {
  it("lists the ports with their USB ids and serial number", async () => {
    await open();

    expect(screen.getByText("USB-SERIAL CH340")).toBeTruthy();
    expect(screen.getByText("1A86:7523")).toBeTruthy();
    expect(screen.getByText("A50285BI")).toBeTruthy();
  });

  it("starts at 115200 8N1 with no flow control and both control lines low", async () => {
    await open();

    expect((screen.getByLabelText("Baud rate") as HTMLSelectElement).value).toBe("115200");
    expect((screen.getByLabelText("Data bits") as HTMLSelectElement).value).toBe("8");
    expect((screen.getByLabelText("Parity") as HTMLSelectElement).value).toBe("none");
    expect((screen.getByLabelText("Stop bits") as HTMLSelectElement).value).toBe("1");
    expect((screen.getByLabelText("Flow control") as HTMLSelectElement).value).toBe("none");
    expect((screen.getByLabelText(/DTR/) as HTMLInputElement).checked).toBe(false);
    expect((screen.getByLabelText(/RTS/) as HTMLInputElement).checked).toBe(false);
  });

  it("will not open without a chosen port", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("alert").textContent).toContain("Choose a port");
  });

  it("sends the chosen port and the line parameters", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.change(screen.getByLabelText("Baud rate"), { target: { value: "9600" } });
    fireEvent.change(screen.getByLabelText("Parity"), { target: { value: "even" } });
    fireEvent.click(screen.getByLabelText(/DTR/));
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit).toHaveBeenCalledWith({
      port: "COM5",
      line: {
        baudRate: 9600,
        dataBits: 8,
        parity: "even",
        stopBits: 1,
        flowControl: "none",
        dtrOnOpen: true,
        rtsOnOpen: false,
      },
      send: { newline: "crlf", localEcho: false, charDelayMs: 0, lineDelayMs: 0 },
    });
  });

  it("sends the chosen send settings with the session", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.change(screen.getByLabelText("Line ending"), { target: { value: "cr" } });
    fireEvent.change(screen.getByLabelText("Character delay (ms)"), { target: { value: "5" } });
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0]?.[0].send).toEqual({
      newline: "cr",
      localEcho: false,
      charDelayMs: 5,
      lineDelayMs: 0,
    });
  });

  it("accepts a custom baud rate inside the range", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.change(screen.getByLabelText("Baud rate"), { target: { value: "custom" } });
    fireEvent.change(screen.getByLabelText("Custom baud rate"), { target: { value: "74880" } });
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0]?.[0].line.baudRate).toBe(74880);
  });

  it.each(["", "abc", "49", "4000001", "9600.5", "-9600"])(
    "refuses the custom baud rate %j",
    async (text) => {
      const { onSubmit } = await open();

      fireEvent.click(screen.getByText("COM5"));
      fireEvent.change(screen.getByLabelText("Baud rate"), { target: { value: "custom" } });
      fireEvent.change(screen.getByLabelText("Custom baud rate"), { target: { value: text } });
      fireEvent.click(screen.getByRole("button", { name: "Open port" }));

      expect(onSubmit).not.toHaveBeenCalled();
      expect(screen.getByRole("alert").textContent).toContain("50");
    },
  );

  it("disables RTS while hardware flow control owns it", async () => {
    await open();

    fireEvent.click(screen.getByLabelText(/RTS/));
    fireEvent.change(screen.getByLabelText("Flow control"), { target: { value: "rtsCts" } });

    const rts = screen.getByLabelText(/RTS/) as HTMLInputElement;
    expect(rts.disabled).toBe(true);
    expect(rts.checked).toBe(false);
  });

  it("shows the backend's refusal and stays open", async () => {
    const onSubmit = vi.fn().mockRejectedValue(new Error("the port is in use by another program"));
    await open(onSubmit);

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

    await waitFor(() =>
      expect(screen.getByRole("alert").textContent).toContain("in use by another program"),
    );
  });

  it("reloads the list on refresh", async () => {
    await open();

    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));

    await waitFor(() => expect(api.listPorts).toHaveBeenCalledTimes(2));
  });

  it("says so when no port is found", async () => {
    api.listPorts.mockResolvedValue([]);
    render(<NewSerialDialog onSubmit={vi.fn()} onCancel={vi.fn()} />);

    expect(await screen.findByText("No serial ports found")).toBeTruthy();
  });

  it("cancels", async () => {
    const { onCancel } = await open();

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(onCancel).toHaveBeenCalled();
  });
});
