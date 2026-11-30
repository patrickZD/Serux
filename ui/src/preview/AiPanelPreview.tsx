import { AiPanel } from "../ai/AiPanel";
import { blankSnapshot, createFakeAi } from "../ai/fakeApi";
import { applyTheme } from "../theme/useTheme";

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
      ],
    }),
  );
  return (
    <div style={{ display: "flex", height: "100vh", justifyContent: "flex-end" }}>
      <AiPanel
        api={api}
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
