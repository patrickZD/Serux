import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { fakeAttachApi, type AttachedFile } from "./attachApi";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import type { ReferenceCard } from "./references";

// Images are attachments (ADR-0063, figures 26 and 27): same button, same drop, same card style.

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  URL.createObjectURL = vi.fn(() => "blob:test-image");
  URL.revokeObjectURL = vi.fn();
});
afterEach(cleanup);

const PIXELS = new Uint8Array([1, 2, 3]).buffer;

const image = (name: string, size = 219136): AttachedFile => ({
  id: `img-${name}`,
  kind: "image",
  mediaType: "image/png",
  name,
  size,
  lines: 0,
  head: [],
});

function Host({ api, attach }: { api: ReturnType<typeof createFakeAi>; attach: ReturnType<typeof fakeAttachApi> }) {
  const [refs, setRefs] = useState<ReferenceCard[]>([]);
  return (
    <AiPanel
      api={api}
      device="thor"
      connectionOpen
      endpointsVersion={0}
      collapsed={false}
      onToggle={() => undefined}
      onOpenSettings={() => undefined}
      references={refs}
      onReferencesChange={setRefs}
      attachApi={attach.api}
    />
  );
}

async function mount(snapshot = blankSnapshot()) {
  const api = createFakeAi(snapshot);
  const attach = fakeAttachApi();
  const view = render(<Host api={api} attach={attach} />);
  await screen.findByRole("textbox");
  const panel = view.container.querySelector(".srx-ai") as HTMLElement;
  panel.getBoundingClientRect = () => ({ left: 100, top: 0, right: 400, bottom: 600, width: 300, height: 600, x: 100, y: 0, toJSON: () => "" });
  await act(async () => undefined);
  return { api, attach };
}

async function addImage(attach: ReturnType<typeof fakeAttachApi>, name = "shot.png") {
  const file = image(name);
  attach.pixels.set(file.id, PIXELS);
  attach.next = { files: [file], refused: [] };
  fireEvent.click(screen.getByRole("button", { name: "Attach files" }));
  await screen.findByRole("button", { name: `View larger: ${name}` });
  return file;
}

const type = (text: string) => {
  fireEvent.change(screen.getByRole("textbox"), { target: { value: text } });
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
};

describe("an image card", () => {
  it("is added by the attach button: a thumbnail, the name and Remove, and no size", async () => {
    const { attach } = await mount();
    await addImage(attach);

    const card = screen.getByRole("listitem");
    expect(within(card).getByText("shot.png")).toBeTruthy();
    expect(within(card).getByRole("button", { name: "Remove reference" })).toBeTruthy();
    expect(card.textContent).not.toMatch(/219|bytes|Bytes/i);
    expect(card.querySelector("img")?.getAttribute("src")).toBe("blob:test-image");
  });

  it("is added by a drop on the panel, like a file", async () => {
    const { attach } = await mount();
    const file = image("dropped.png");
    attach.pixels.set(file.id, PIXELS);

    act(() => attach.drop({ files: [file], refused: [], x: 200, y: 100 }));

    expect(await screen.findByRole("button", { name: "View larger: dropped.png" })).toBeTruthy();
  });

  it("opens the large preview when the thumbnail is clicked", async () => {
    const { attach } = await mount();
    await addImage(attach);

    fireEvent.click(screen.getByRole("button", { name: "View larger: shot.png" }));

    const dialog = await screen.findByRole("dialog", { name: "Image preview: shot.png" });
    expect(within(dialog).getByRole("img", { name: "shot.png" }).getAttribute("src")).toBe("blob:test-image");
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("is refused in one line when the model takes no images, with no card", async () => {
    const { attach } = await mount();
    attach.next = { files: [], refused: [{ name: "shot.png", reason: "no_vision", model: "qwen-text" }] };

    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));

    expect(await screen.findByText("qwen-text doesn't take images")).toBeTruthy();
    expect(screen.queryByRole("listitem")).toBeNull();
  });

  it("refuses a fifth image and a folder with one sentence each", async () => {
    const { attach } = await mount();
    attach.next = { files: ["a", "b", "c", "d", "e"].map((n) => image(`${n}.png`, 10 + n.charCodeAt(0))), refused: [] };
    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));
    expect(await screen.findByText("At most 4 images in one message.")).toBeTruthy();
    expect(screen.getAllByRole("listitem")).toHaveLength(4);

    attach.next = { files: [], refused: [{ name: "captures", reason: "directory" }] };
    fireEvent.click(screen.getByRole("button", { name: "Attach files" }));
    expect(await screen.findByText("Folders can't be added")).toBeTruthy();
  });
});

describe("sending a message with images", () => {
  it("asks first, lists this message's images, and sends only after Send", async () => {
    const { api, attach } = await mount();
    const file = await addImage(attach);

    type("what is this");

    const dialog = await screen.findByRole("alertdialog", { name: "Confirm this image before sending" });
    expect(within(dialog).getByText("shot.png")).toBeTruthy();
    expect(api.sentImages).toEqual([]);

    fireEvent.click(within(dialog).getByRole("button", { name: "Send" }));
    await waitFor(() => expect(api.sentImages).toEqual([[file.id]]));
    expect(api.sentRefs[0]).toEqual([{ kind: "image", id: file.id }]);
    await waitFor(() => expect(screen.queryByRole("listitem")).toBeNull());
  });

  it("sends nothing on Cancel and keeps the card", async () => {
    const { api, attach } = await mount();
    await addImage(attach);

    type("what is this");
    const dialog = await screen.findByRole("alertdialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));

    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(api.sentImages).toEqual([]);
    expect(screen.getByRole("button", { name: "View larger: shot.png" })).toBeTruthy();
  });

  it("asks again for the next message with images: nothing is remembered", async () => {
    const { api, attach } = await mount();
    await addImage(attach, "one.png");
    type("first");
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Send" }));
    await waitFor(() => expect(api.sentImages).toHaveLength(1));
    await waitFor(() => expect(screen.queryByRole("listitem")).toBeNull());

    await addImage(attach, "two.png");
    type("second");

    expect(await screen.findByRole("alertdialog")).toBeTruthy();
    expect(api.sentImages).toHaveLength(1);
  });

  it("shows the model's name and keeps the card when the send is refused for the model", async () => {
    const { api, attach } = await mount();
    await addImage(attach);
    api.failNext("image_unsupported");

    type("what is this");
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Send" }));

    expect(await screen.findByText(/doesn't take images/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "View larger: shot.png" })).toBeTruthy();
  });
});

describe("an image of a resumed conversation", () => {
  it("shows 'Image, not saved' because the app holds no pixels for it", async () => {
    await mount(
      blankSnapshot({
        items: [{ kind: "user", itemId: 1, text: "what is this", refs: [{ kind: "image", id: "from-before" }] }],
      }),
    );

    expect(await screen.findByText("Image, not saved")).toBeTruthy();
  });
});
