export type EnhanceMode = "agent" | "coding" | "concise";

export interface ModelProfile {
  id: string;
  name: string;
  base_url: string;
  api_key: string;
  model: string;
  keep_alive: string;
  disable_thinking: boolean;
}

export interface ModelConfig {
  base_url: string;
  api_key: string;
  model: string;
  keep_alive: string;
  hotkey: string;
  auto_read_clipboard: boolean;
  disable_thinking: boolean;
  active_profile_id: string;
  profiles: ModelProfile[];
}

export type StreamEvent =
  | { event: "Delta"; data: string }
  | { event: "Done" }
  | { event: "Error"; data: string };

export const DEFAULT_PROFILES: ModelProfile[] = [
  {
    id: "ollama-local",
    name: "本地 Ollama",
    base_url: "http://127.0.0.1:11434/v1",
    api_key: "ollama",
    model: "qwen3.5-9b:8k",
    keep_alive: "30m",
    disable_thinking: true
  },
  {
    id: "strata-qwen4",
    name: "本地 Strata (Qwen4)",
    base_url: "http://127.0.0.1:8081/v1",
    api_key: "",
    model: "qwen4-35b-a3b-compact",
    keep_alive: "",
    disable_thinking: true
  },
  {
    id: "deepseek",
    name: "DeepSeek",
    base_url: "https://api.deepseek.com/v1",
    api_key: "",
    model: "deepseek-chat",
    keep_alive: "",
    disable_thinking: false
  },
  {
    id: "dashscope",
    name: "通义千问",
    base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1",
    api_key: "",
    model: "qwen-turbo",
    keep_alive: "",
    disable_thinking: false
  },
  {
    id: "zhipu",
    name: "智谱 BigModel",
    base_url: "https://open.bigmodel.cn/api/paas/v4",
    api_key: "",
    model: "glm-4-flash",
    keep_alive: "",
    disable_thinking: false
  },
  {
    id: "siliconflow",
    name: "硅基流动",
    base_url: "https://api.siliconflow.cn/v1",
    api_key: "",
    model: "Qwen/Qwen2.5-7B-Instruct",
    keep_alive: "",
    disable_thinking: false
  }
];

export const DEFAULT_CONFIG: ModelConfig = {
  base_url: DEFAULT_PROFILES[0].base_url,
  api_key: DEFAULT_PROFILES[0].api_key,
  model: DEFAULT_PROFILES[0].model,
  keep_alive: DEFAULT_PROFILES[0].keep_alive,
  hotkey: "Alt+Shift+Space",
  auto_read_clipboard: true,
  disable_thinking: DEFAULT_PROFILES[0].disable_thinking,
  active_profile_id: DEFAULT_PROFILES[0].id,
  profiles: DEFAULT_PROFILES
};
