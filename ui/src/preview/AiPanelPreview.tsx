import { AiPanel } from "../ai/AiPanel";
import { blankSnapshot, createFakeAi } from "../ai/fakeApi";
import { createFakeCheckpoints, point } from "../ai/fakeCheckpoint";
import { applyTheme } from "../theme/useTheme";

// One checkpoint before each question, so the dots of figure 5 are drawn.
const checkpoints = createFakeCheckpoints();
checkpoints.setList([point("cp-1", { messageCount: 0 }), point("cp-2", { messageCount: 2, turn: 2 })]);

/**
 * `#ai-panel`: the real AI sidebar with the conversation of mockup figure 5, to
 * compare its size, spacing and colours with the figure. Development builds only.
 * `#ai-panel?theme=light` for the light theme.
 */
export function AiPanelPreview() {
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
        // A second question, so the line and the dot above a later question can be compared.
        { kind: "user", itemId: 3, text: "系统也有 mac80211.ko，它的 vermagic 同样匹配，但没有加载；是怎么判断的？", refs: [] },
      ],
    }),
  );
  // The first answer is rated, so the tags and the note of the feedback row (figure 5) are drawn.
  void api.feedback(null, 2, {
    state: "helpful",
    tags: ["root_cause_right", "skill_reusable"],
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
