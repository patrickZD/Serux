import { createFakeAi, type FakeAi } from "../ai/fakeApi";

/**
 * A scripted inline chat for the terminal preview (development only): each
 * question gets a reading step and a reply that arrives word by word, so the box
 * can be looked at in a browser without a model.
 */
export function previewInlineApi(): FakeAi {
  const fake = createFakeAi();
  fake.setOptions([
    { id: "lab", name: "Lab vLLM", model: "qwen2.5-32b", protocol: "openai", analysisOnly: false },
    { id: "cloud", name: "Claude", model: "claude-opus-5-5", protocol: "anthropic", analysisOnly: false },
  ]);
  let next = 1;
  let turn = 0;
  const send = fake.send;
  fake.send = async (key, device, text, refs, confirm) => {
    await send(key, device, text, refs, confirm);
    turn += 1;
    const [question, step, answer] = [next, next + 1, next + 2];
    next += 3;
    fake.emit({ type: "turn_started", turn, endpoint: "lab", model: "qwen2.5-32b" });
    fake.emit({ type: "item_completed", item: { kind: "user", itemId: question, text, refs } });
    // Thinking first, then the reading step, then the reply as it is written.
    fake.emit({ type: "item_started", item: { kind: "reasoning", itemId: question + 100, summary: "", interrupted: false } });
    fake.emit({ type: "item_delta", itemId: question + 100, delta: "The user asks about an address; read the terminal first." });
    await new Promise((r) => setTimeout(r, 900));
    fake.emit({
      type: "item_completed",
      item: { kind: "reasoning", itemId: question + 100, summary: "The user asks about an address; read the terminal first.", interrupted: false },
    });
    fake.emit({
      type: "item_completed",
      item: {
        kind: "tool_call",
        itemId: step,
        callId: `c${step}`,
        name: "read_terminal",
        input: '{"connection":"com:preview","lines":40}',
        state: "done",
        summary: "40 行",
      },
    });
    fake.emit({ type: "item_started", item: { kind: "assistant", itemId: answer, text: "", interrupted: false } });
    const words =
      "10.0.12.1 是板子 eth0 的网关（10.0.12.84 的同网段）。三个包全部丢失，先看本机到它的路由和 ARP：ip route get 10.0.12.1，再 ip neigh show 10.0.12.1。".split(
        /(?<=[，。：])/,
      );
    for (const word of words) {
      await new Promise((r) => setTimeout(r, 120));
      fake.emit({ type: "item_delta", itemId: answer, delta: word });
    }
    fake.emit({
      type: "item_completed",
      item: { kind: "assistant", itemId: answer, text: words.join(""), interrupted: false },
    });
    fake.emit({ type: "turn_completed", turn, stopReason: "end_turn", usage: null, elapsedMs: 900 });
  };
  return fake;
}
