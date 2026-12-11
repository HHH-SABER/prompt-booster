export type EnhanceMode = "agent" | "coding" | "concise";

export interface ModelConfig {
  base_url: string;
  api_key: string;
  model: string;
  keep_alive: string;
  hotkey: string;
  auto_read_clipboard: boolean;
  disable_thinking: boolean;
}

export type StreamEvent =
  | { event: "Delta"; data: string }
  | { event: "Done" }
  | { event: "Error"; data: string };

export const DEFAULT_CONFIG: ModelConfig = {
  base_url: "http://127.0.0.1:11434/v1",
  api_key: "ollama",
  model: "qwen3.5-9b:latest",
  keep_alive: "30m",
  hotkey: "Alt+Shift+Space",
  auto_read_clipboard: true,
  disable_thinking: true
};
