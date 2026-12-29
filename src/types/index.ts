export type EnhanceMode = "agent" | "coding" | "concise";

export type OutputLanguage = "auto" | "en" | "zh";

export interface ModelProfile {
  id: string;
  name: string;
  base_url: string;
  api_key: string;
  model: string;
  keep_alive: string;
  disable_thinking: boolean;
  output_lang: OutputLanguage;
}

export type SettingsTab = "model" | "stt" | "general";

export type SttEngine =
  | "auto"
  | "sensevoice-local"
  | "whisper-local"
  | "local-discovered"
  | "openai-compat";

export type SttLanguage = "auto" | "zh" | "en";

export interface SttConfig {
  enabled: boolean;
  engine: SttEngine;
  base_url: string;
  api_key: string;
  model: string;
  language: SttLanguage;
  auto_enhance: boolean;
  use_cn_mirror: boolean;
  local_dir: string;
  local_kind: string;
  scan_dirs: string[];
}

export const DEFAULT_STT_CONFIG: SttConfig = {
  enabled: true,
  engine: "auto",
  base_url: "http://127.0.0.1:8000/v1",
  api_key: "",
  model: "whisper-1",
  language: "auto",
  auto_enhance: false,
  use_cn_mirror: true,
  local_dir: "",
  local_kind: "",
  scan_dirs: []
};

export interface ModelConfig {
  base_url: string;
  api_key: string;
  model: string;
  keep_alive: string;
  hotkey: string;
  auto_read_clipboard: boolean;
  disable_thinking: boolean;
  output_lang: OutputLanguage;
  active_profile_id: string;
  profiles: ModelProfile[];
  stt: SttConfig;
}

export interface DiscoveredModel {
  id: string;
  size_label: string | null;
  is_chat_model: boolean;
}

export interface AutostartStatus {
  supported: boolean;
  enabled: boolean;
}

export interface DiscoveredService {
  id: string;
  provider: string;
  label: string;
  base_url: string;
  api_key: string;
  keep_alive: string;
  models: DiscoveredModel[];
}

export interface ManagedSttEngine {
  id: string;
  name: string;
  description: string;
  size_label: string;
  recommended: boolean;
  installed: boolean;
  ready: boolean;
  install_dir: string;
  platform_supported: boolean;
}

export interface DiscoveredSttService {
  label: string;
  base_url: string;
  model: string;
  api_type: string;
}

export interface DiscoveredLocalStt {
  id: string;
  kind: string;
  name: string;
  dir: string;
  detail: string;
}

export interface SttScanResult {
  managed_engines: ManagedSttEngine[];
  detected_services: DiscoveredSttService[];
  discovered_local_engines: DiscoveredLocalStt[];
}

export type SttDownloadEvent =
  | { event: "Stage"; data: string }
  | {
      event: "Progress";
      data: {
        downloaded: number;
        total: number | null;
        percent: number;
        message: string;
      };
    }
  | { event: "Done" }
  | { event: "Error"; data: string };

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
    disable_thinking: true,
    output_lang: "auto"
  },
  {
    id: "strata-qwen4",
    name: "本地 Strata (Qwen4)",
    base_url: "http://127.0.0.1:8081/v1",
    api_key: "",
    model: "qwen4-35b-a3b-compact",
    keep_alive: "",
    disable_thinking: true,
    output_lang: "auto"
  },
  {
    id: "deepseek",
    name: "DeepSeek",
    base_url: "https://api.deepseek.com/v1",
    api_key: "",
    model: "deepseek-chat",
    keep_alive: "",
    disable_thinking: false,
    output_lang: "auto"
  },
  {
    id: "dashscope",
    name: "通义千问",
    base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1",
    api_key: "",
    model: "qwen-turbo",
    keep_alive: "",
    disable_thinking: false,
    output_lang: "auto"
  },
  {
    id: "zhipu",
    name: "智谱 BigModel",
    base_url: "https://open.bigmodel.cn/api/paas/v4",
    api_key: "",
    model: "glm-4-flash",
    keep_alive: "",
    disable_thinking: false,
    output_lang: "auto"
  },
  {
    id: "siliconflow",
    name: "硅基流动",
    base_url: "https://api.siliconflow.cn/v1",
    api_key: "",
    model: "Qwen/Qwen2.5-7B-Instruct",
    keep_alive: "",
    disable_thinking: false,
    output_lang: "auto"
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
  output_lang: "auto",
  active_profile_id: DEFAULT_PROFILES[0].id,
  profiles: DEFAULT_PROFILES,
  stt: DEFAULT_STT_CONFIG
};
