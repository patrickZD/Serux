// Built-in model info lookup table (DESIGN.md §3.6).
// Match by substring: a model id containing "opus-4" matches the "claude-opus-4" entry.

export interface ModelInfo {
  contextWindow: number;
  vision: boolean;
  thinking: boolean;
  provider: string;
}

const MODEL_TABLE: readonly { pattern: string; info: ModelInfo }[] = [
  // Anthropic
  { pattern: "claude-3-opus", info: { contextWindow: 200_000, vision: true, thinking: false, provider: "Anthropic" } },
  { pattern: "claude-3-sonnet", info: { contextWindow: 200_000, vision: true, thinking: false, provider: "Anthropic" } },
  { pattern: "claude-3-haiku", info: { contextWindow: 200_000, vision: true, thinking: false, provider: "Anthropic" } },
  { pattern: "claude-3.5-sonnet", info: { contextWindow: 200_000, vision: true, thinking: false, provider: "Anthropic" } },
  { pattern: "claude-3.5-haiku", info: { contextWindow: 200_000, vision: true, thinking: false, provider: "Anthropic" } },
  { pattern: "claude-sonnet-4", info: { contextWindow: 200_000, vision: true, thinking: true, provider: "Anthropic" } },
  { pattern: "claude-opus-4", info: { contextWindow: 200_000, vision: true, thinking: true, provider: "Anthropic" } },
  { pattern: "claude-sonnet-5-5", info: { contextWindow: 200_000, vision: true, thinking: true, provider: "Anthropic" } },
  { pattern: "claude-opus-5-5", info: { contextWindow: 200_000, vision: true, thinking: true, provider: "Anthropic" } },
  { pattern: "claude-haiku-5-5", info: { contextWindow: 200_000, vision: true, thinking: true, provider: "Anthropic" } },
  { pattern: "claude-fable-5-2", info: { contextWindow: 200_000, vision: true, thinking: true, provider: "Anthropic" } },
  // OpenAI
  { pattern: "gpt-4o-mini", info: { contextWindow: 128_000, vision: true, thinking: false, provider: "OpenAI" } },
  { pattern: "gpt-4o", info: { contextWindow: 128_000, vision: true, thinking: false, provider: "OpenAI" } },
  { pattern: "gpt-4-turbo", info: { contextWindow: 128_000, vision: true, thinking: false, provider: "OpenAI" } },
  { pattern: "gpt-4", info: { contextWindow: 8_192, vision: false, thinking: false, provider: "OpenAI" } },
  { pattern: "gpt-3.5-turbo", info: { contextWindow: 16_385, vision: false, thinking: false, provider: "OpenAI" } },
  { pattern: "o1-mini", info: { contextWindow: 128_000, vision: false, thinking: true, provider: "OpenAI" } },
  { pattern: "o1", info: { contextWindow: 200_000, vision: true, thinking: true, provider: "OpenAI" } },
  { pattern: "o3-mini", info: { contextWindow: 200_000, vision: false, thinking: true, provider: "OpenAI" } },
  { pattern: "o3", info: { contextWindow: 200_000, vision: true, thinking: true, provider: "OpenAI" } },
  { pattern: "o4-mini", info: { contextWindow: 200_000, vision: true, thinking: true, provider: "OpenAI" } },
  // DeepSeek
  { pattern: "deepseek-reasoner", info: { contextWindow: 64_000, vision: false, thinking: true, provider: "DeepSeek" } },
  { pattern: "deepseek-coder", info: { contextWindow: 128_000, vision: false, thinking: false, provider: "DeepSeek" } },
  { pattern: "deepseek-chat", info: { contextWindow: 64_000, vision: false, thinking: false, provider: "DeepSeek" } },
];

/** Find model info by substring match. More specific patterns are listed first where needed. */
export function lookupModelInfo(modelId: string): ModelInfo | null {
  const lower = modelId.toLowerCase();
  for (const entry of MODEL_TABLE) {
    if (lower.includes(entry.pattern)) {
      return entry.info;
    }
  }
  return null;
}

/** Derive the provider display name from a model id, falling back to endpointName. */
export function deriveProvider(modelId: string, endpointName: string): string {
  const info = lookupModelInfo(modelId);
  if (info !== null) {
    return info.provider;
  }
  const lower = modelId.toLowerCase();
  if (lower.includes("claude")) return "Anthropic";
  if (/\b(gpt|o1|o3|o4)\b/.test(lower)) return "OpenAI";
  if (lower.includes("deepseek")) return "DeepSeek";
  return endpointName;
}
