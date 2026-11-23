import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { useWhatsNew } from "./useWhatsNew";

// DESIGN.md 3.1.13: opens once for a version that has pages and was not seen,
// not before the first-run questions are answered, and closing records the version.

type Props = Parameters<typeof useWhatsNew>[0];

function setup(over: Partial<Props> = {}) {
  const save = vi.fn().mockResolvedValue(undefined);
  const props: Props = { version: "0.2.0", seen: null, ready: true, save, ...over };
  const hook = renderHook((p: Props) => useWhatsNew(p), { initialProps: props });
  return { ...hook, save, props };
}

describe("useWhatsNew opening by itself", () => {
  it("opens for a version with pages that was never seen", () => {
    expect(setup().result.current.open).toBe(true);
  });

  it("opens when an older version was the one seen", () => {
    expect(setup({ seen: "0.1.0" }).result.current.open).toBe(true);
  });

  it("does not open when this version was seen", () => {
    expect(setup({ seen: "0.2.0" }).result.current.open).toBe(false);
  });

  it("does not open for a version with no pages", () => {
    expect(setup({ version: "0.1.0" }).result.current.open).toBe(false);
  });

  it("waits until the first-run questions are answered, then opens", () => {
    const { result, rerender, props } = setup({ ready: false });
    expect(result.current.open).toBe(false);

    rerender({ ...props, ready: true });

    expect(result.current.open).toBe(true);
  });

  it("does not open again by itself after it was closed, even if the record did not arrive", () => {
    const { result, rerender, props } = setup();
    act(() => result.current.close());

    rerender({ ...props });
    rerender({ ...props, ready: false });
    rerender({ ...props, ready: true });

    expect(result.current.open).toBe(false);
  });
});

describe("useWhatsNew closing", () => {
  it("closes and records the version that was shown", () => {
    const { result, save } = setup({ seen: "0.1.0" });

    act(() => result.current.close());

    expect(result.current.open).toBe(false);
    expect(save).toHaveBeenCalledTimes(1);
    expect(save).toHaveBeenCalledWith("0.2.0");
  });

  it("closes even when the record cannot be written", async () => {
    const save = vi.fn().mockRejectedValue(new Error("disk full"));
    const { result } = setup({ save });

    await act(async () => result.current.close());

    expect(result.current.open).toBe(false);
  });
});

describe("useWhatsNew shown again on request", () => {
  it("opens from the menu even when the version was seen", () => {
    const { result } = setup({ seen: "0.2.0" });

    act(() => result.current.show());

    expect(result.current.open).toBe(true);
  });

  it("records the version again when it is closed after being reopened", () => {
    const { result, save } = setup({ seen: "0.2.0" });
    act(() => result.current.show());

    act(() => result.current.close());

    expect(save).toHaveBeenCalledWith("0.2.0");
  });

  it("does nothing for a version with no pages", () => {
    const { result } = setup({ version: "0.1.0" });

    act(() => result.current.show());

    expect(result.current.open).toBe(false);
  });
});
