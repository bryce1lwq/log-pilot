export function isLocalBaseUrl(url: string): boolean {
  const lower = url.toLowerCase();
  return (
    lower.includes("localhost") ||
    lower.includes("127.0.0.1") ||
    lower.includes("[::1]")
  );
}

export function getPresetModelsForBaseUrl(apiBaseUrl: string): string[] {
  const lower = apiBaseUrl.toLowerCase();
  if (lower.includes("deepseek")) {
    return ["deepseek-chat", "deepseek-reasoner"];
  }
  if (isLocalBaseUrl(lower) || lower.includes("11434")) {
    return [
      "qwen2.5-coder:14b",
      "qwen2.5-coder:7b",
      "deepseek-r1:14b",
      "deepseek-r1:8b",
      "llama3.1:8b",
    ];
  }
  if (lower.includes("dashscope")) {
    return ["qwen-max", "qwen-plus", "qwen-turbo", "qwen-coder-plus"];
  }
  return [
    "gpt-5.4-mini",
    "gpt-5",
    "gpt-4o-mini",
    "gpt-4o",
    "deepseek-chat",
    "deepseek-reasoner",
    "claude-sonnet-4-5",
  ];
}
