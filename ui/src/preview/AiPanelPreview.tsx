import { useEffect } from "react";

import { AiPanel } from "../ai/AiPanel";
import type { EndpointOption } from "../ai/api";
import { blankSnapshot, createFakeAi } from "../ai/fakeApi";
import { createFakeCheckpoints, point } from "../ai/fakeCheckpoint";
import { applyTheme } from "../theme/useTheme";

// One checkpoint before each question, so the dots of figure 5 are drawn.
const checkpoints = createFakeCheckpoints();
checkpoints.setList([point("cp-1", { messageCount: 0 }), point("cp-2", { messageCount: 2, turn: 2 })]);

/** The Skills of the preview (T163): two that load, one that does not, one a personal Skill hides. */
const SKILLS = [
  { name: "eth-no-connectivity", source: "personal", version: "1.2", description: "以太网链路排查", problem: null },
  { name: "thermal-check", source: "builtin", version: null, description: "温度与风扇排查", problem: null },
  { name: "broken-skill", source: "personal", version: null, description: null, problem: "frontmatter_invalid" },
  { name: "flash-check", source: "builtin", version: "1.0.0", description: null, problem: "overridden" },
] as const;

/**
 * `?open=menu` types `/` into the box and `?open=picker` opens the model picker, so a screenshot can
 * show them (the real panel keeps both states inside).
 */
function useAutoOpen() {
  useEffect(() => {
    const open = /open=(\w+)/.exec(window.location.hash)?.[1];
    const timer = window.setTimeout(() => {
      if (open === "menu") {
        const box = document.querySelector("textarea");
        const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")?.set;
        if (box !== null && set !== undefined) {
          set.call(box, "/");
          box.dispatchEvent(new Event("input", { bubbles: true }));
        }
      } else if (open === "picker") {
        document.querySelector<HTMLButtonElement>(".srx-ai__pickbtn")?.click();
      }
    }, 300);
    return () => window.clearTimeout(timer);
  }, []);
}

/**
 * `#ai-panel`: the real AI sidebar with the conversation of mockup figure 5, to
 * compare its size, spacing and colours with the figure. Development builds only.
 * `#ai-panel?theme=light` for the light theme.
 */
export function AiPanelPreview() {
  useAutoOpen();
  applyTheme(window.location.hash.includes("theme=light") ? "light" : "dark");
  const api = createFakeAi(
    blankSnapshot({
      seq: 2,
      endpoint: { id: "lab", name: "Lab vLLM", model: "claude-opus-5-5" },
      items: [
        { kind: "user", itemId: 1, text: "以太网 ping 网关 100% 丢包，查一下。", refs: [] },
        {
          kind: "assistant",
          itemId: 2,
          text: "这是我准备在板子上跑的命令：\n\n```bash\nethtool eth0 # 看物理链路\nip neigh show dev eth0 # ARP 缓存\nss -tnp\n```",
          interrupted: false,
        },
        // The Skill the model loaded, as figure 5 draws its row.
        {
          kind: "tool_call",
          itemId: 4,
          callId: "c4",
          name: "load_skill",
          input: '{"name":"eth-no-connectivity"}',
          state: "done",
          summary: "eth-no-connectivity",
          result:
            '<skill name="eth-no-connectivity" version="1.2" source="personal" file="SKILL.md" untrusted="true">\nsteps\n</skill>',
        },
        { kind: "notice", itemId: 5, notice: "skill_loaded", text: "thermal-check\t\tbuiltin" },
        // A second question, so the line and the dot above a later question can be compared.
        { kind: "user", itemId: 3, text: "系统也有 mac80211.ko，它的 vermagic 同样匹配，但没有加载；是怎么判断的？", refs: [] },
      ],
    }),
  );
  // Several providers, so the two-level model list (DESIGN.md 3.6) can be looked at.
  const model = (id: string, name: string, m: string): EndpointOption => ({
    id,
    name,
    model: m,
    protocol: m.startsWith("claude") ? "anthropic" : "openai",
    analysisOnly: false,
  });
  api.setOptions([
    model("lab", "Anthropic", "claude-opus-5-5"),
    model("c2", "Anthropic", "claude-sonnet-5-5"),
    model("c3", "Anthropic", "claude-haiku-5-5"),
    model("o1", "OpenAI", "gpt-6.2-astra"),
    model("o2", "OpenAI", "gpt-6.2-sol"),
    model("g1", "Gemini", "gemini-4-argon"),
    model("g2", "Gemini", "gemini-4-neon"),
    model("d1", "DeepSeek", "deepseek-v4-flash"),
    model("d2", "DeepSeek", "deepseek-v4-pro"),
    model("z1", "GLM", "glm-5.3"),
  ]);
  api.setSkills([...SKILLS].map((s) => ({ ...s })));
  // The first answer is rated, so the reasons and the note of the feedback row (figure 5) are drawn.
  void api.feedback(null, 2, {
    state: "resolved_full",
    tags: [],
    keyStep: true,
    note: "网口驱动版本不对",
  });
  return (
    <div style={{ display: "flex", height: "100vh", justifyContent: "flex-end" }}>
      <AiPanel
        api={api}
        checkpoints={checkpoints}
        device="thor"
        connectionOpen
        endpointsVersion={0}
        collapsed={false}
        onToggle={() => undefined}
        onOpenSettings={() => undefined}
      />
    </div>
  );
}
