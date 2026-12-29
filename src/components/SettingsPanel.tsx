import { useCallback, useEffect, useRef, useState } from "react";
import type { Dispatch, SetStateAction } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import {
  DEFAULT_STT_CONFIG,
  type AutostartStatus,
  type DiscoveredService,
  type ManagedSttEngine,
  type ModelConfig,
  type ModelProfile,
  type OutputLanguage,
  type SettingsTab,
  type SttConfig,
  type SttDownloadEvent,
  type SttEngine,
  type SttLanguage,
  type SttScanResult
} from "../types";

export interface SettingsPanelProps {
  config: ModelConfig;
  setConfig: Dispatch<SetStateAction<ModelConfig>>;
  initialTab: SettingsTab;
  onSave: () => Promise<void>;
  onCancel: () => void;
  onPersistConfig: (next: ModelConfig) => Promise<void>;
  settingsError: string | null;
  setSettingsError: (err: string | null) => void;
  recordingHotkey: boolean;
  setRecordingHotkey: (v: boolean) => void;
  hotkeyPreview: string;
  setHotkeyPreview: (v: string) => void;
  onRefreshSttStatus?: () => void;
}

const HOTKEY_PRESETS = [
  "Alt+Shift+Space",
  "Ctrl+Shift+Space",
  "Ctrl+Alt+P",
  "Alt+Q"
];

const MODIFIER_CODES = new Set([
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "ShiftLeft",
  "ShiftRight",
  "MetaLeft",
  "MetaRight"
]);

const SPECIAL_CODE_MAP: Record<string, string> = {
  Space: "Space",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Backquote: "Backquote",
  Minus: "Minus",
  Equal: "Equal",
  BracketLeft: "BracketLeft",
  BracketRight: "BracketRight",
  Backslash: "Backslash",
  Semicolon: "Semicolon",
  Quote: "Quote",
  Comma: "Comma",
  Period: "Period",
  Slash: "Slash",
  Tab: "Tab",
  Enter: "Enter",
  Backspace: "Backspace",
  Delete: "Delete",
  Insert: "Insert",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown"
};

const ENGINE_LABELS: Record<SttEngine, string> = {
  auto: "自动选择",
  "sensevoice-local": "SenseVoice 本地离线",
  "whisper-local": "Whisper 本地离线",
  "local-discovered": "本机已部署",
  "openai-compat": "OpenAI 兼容接口"
};

function parseScanDirs(text: string): string[] {
  return Array.from(
    new Set(
      text
        .split(/[,，;；\r\n]+/)
        .map((dir) => dir.trim())
        .filter(Boolean)
    )
  );
}

function dirBasename(dir: string): string {
  const parts = dir.trim().split(/[\\/]+/).filter(Boolean);
  return parts[parts.length - 1] ?? dir.trim();
}

function normalizePath(dir: string): string {
  return dir.trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

function mapMainKey(code: string): string | null {
  if (MODIFIER_CODES.has(code)) return null;
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;
  return SPECIAL_CODE_MAP[code] ?? null;
}

function formatShortcutFromEvent(e: KeyboardEvent): {
  shortcut: string | null;
  preview: string;
} {
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Super");

  const mainKey = mapMainKey(e.code);
  if (!mainKey) {
    return {
      shortcut: null,
      preview:
        mods.length > 0
          ? `${mods.join("+")}+...`
          : "请按下组合键（如 Alt+Shift+Space）"
    };
  }
  if (mods.length === 0) {
    return {
      shortcut: null,
      preview: `需搭配 Ctrl / Alt / Shift 修饰键（不能单独使用 ${mainKey}）`
    };
  }
  const combined = [...mods, mainKey].join("+");
  return { shortcut: combined, preview: combined };
}

function normalizeBaseUrl(baseUrl: string): string {
  return baseUrl.trim().replace(/\/+$/, "").toLowerCase();
}

function profileTopLevelFields(profile: ModelProfile) {
  return {
    base_url: profile.base_url,
    api_key: profile.api_key,
    model: profile.model,
    keep_alive: profile.keep_alive,
    disable_thinking: profile.disable_thinking,
    output_lang: profile.output_lang ?? "auto"
  };
}

function activateProfile(
  prev: ModelConfig,
  profiles: ModelProfile[],
  target: ModelProfile
): ModelConfig {
  return {
    ...prev,
    ...profileTopLevelFields(target),
    active_profile_id: target.id,
    profiles
  };
}

function errorMessage(err: unknown): string {
  if (typeof err === "string" && err.trim()) return err;
  if (err instanceof Error && err.message) return err.message;
  return String(err);
}

function clampPercent(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(100, value));
}

interface DownloadProgressState {
  engineId: string;
  percent: number;
  message: string;
  stage: string | null;
}

export function SettingsPanel({
  config,
  setConfig,
  initialTab,
  onSave,
  onCancel,
  onPersistConfig,
  settingsError,
  setSettingsError,
  recordingHotkey,
  setRecordingHotkey,
  hotkeyPreview,
  setHotkeyPreview,
  onRefreshSttStatus
}: SettingsPanelProps) {
  const [activeTab, setActiveTab] = useState<SettingsTab>(initialTab);
  const [models, setModels] = useState<string[]>([]);
  const [modelsStatus, setModelsStatus] = useState<string | null>(null);
  const [loadingModels, setLoadingModels] = useState(false);

  const [localServices, setLocalServices] = useState<DiscoveredService[]>([]);
  const [scanningModels, setScanningModels] = useState(false);
  const [modelScanStatus, setModelScanStatus] = useState<string | null>(null);
  const [modelScanNotice, setModelScanNotice] = useState<string | null>(null);
  const [expandedNonChat, setExpandedNonChat] = useState<Record<string, boolean>>({});

  const [sttScan, setSttScan] = useState<SttScanResult | null>(null);
  const [sttScanLoading, setSttScanLoading] = useState(false);
  const [sttScanStatus, setSttScanStatus] = useState<string | null>(null);
  const [sttNotice, setSttNotice] = useState<string | null>(null);
  const [downloadProgress, setDownloadProgress] =
    useState<DownloadProgressState | null>(null);
  const [installingId, setInstallingId] = useState<string | null>(null);
  const [removingId, setRemovingId] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const [autostartSupported, setAutostartSupported] = useState(false);
  const [autostartEnabled, setAutostartEnabled] = useState(false);
  const [savedAutostartEnabled, setSavedAutostartEnabled] = useState(false);

  const configRef = useRef(config);
  const installingRef = useRef(false);
  const sttAutoScannedRef = useRef(false);
  configRef.current = config;

  const stt = config.stt ?? DEFAULT_STT_CONFIG;
  const [scanDirsText, setScanDirsText] = useState(
    (stt.scan_dirs ?? []).join("; ")
  );

  useEffect(() => {
    setScanDirsText((config.stt?.scan_dirs ?? []).join("; "));
  }, [config.stt?.scan_dirs]);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const status = await invoke<AutostartStatus>("get_autostart_status");
        if (cancelled) return;
        setAutostartSupported(status.supported);
        setAutostartEnabled(status.enabled);
        setSavedAutostartEnabled(status.enabled);
      } catch {
        // 静默忽略，保持默认
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    setActiveTab(initialTab);
    if (initialTab !== "general") {
      setRecordingHotkey(false);
      setHotkeyPreview("");
    }
  }, [initialTab, setHotkeyPreview, setRecordingHotkey]);

  useEffect(() => {
    if (!recordingHotkey) return;
    const onCaptureKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setRecordingHotkey(false);
        setHotkeyPreview("");
        return;
      }
      const { shortcut, preview } = formatShortcutFromEvent(e);
      setHotkeyPreview(preview);
      if (shortcut) {
        setConfig((prev) => ({ ...prev, hotkey: shortcut }));
        setSettingsError(null);
        setRecordingHotkey(false);
        setHotkeyPreview("");
      }
    };
    const onCaptureKeyUp = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", onCaptureKeyDown, true);
    window.addEventListener("keyup", onCaptureKeyUp, true);
    return () => {
      window.removeEventListener("keydown", onCaptureKeyDown, true);
      window.removeEventListener("keyup", onCaptureKeyUp, true);
    };
  }, [
    recordingHotkey,
    setConfig,
    setHotkeyPreview,
    setRecordingHotkey,
    setSettingsError
  ]);

  const selectProfile = (profileId: string) => {
    const target = config.profiles.find((p) => p.id === profileId);
    if (!target) return;
    setConfig((prev) =>
      activateProfile(prev, prev.profiles, target)
    );
    setModels([]);
    setModelsStatus(null);
    setModelScanNotice(null);
    setSettingsError(null);
  };

  const updateActiveProfile = (patch: Partial<ModelProfile>) => {
    setConfig((prev) => {
      const nextProfiles = prev.profiles.map((p) =>
        p.id === prev.active_profile_id ? { ...p, ...patch } : p
      );
      const updated = nextProfiles.find((p) => p.id === prev.active_profile_id);
      if (!updated) return { ...prev, profiles: nextProfiles };
      return {
        ...prev,
        ...profileTopLevelFields(updated),
        profiles: nextProfiles
      };
    });
  };

  const handleAddProfile = () => {
    const id = `custom-${Date.now()}`;
    const nextProfile: ModelProfile = {
      id,
      name: `自定义方案 ${config.profiles.length + 1}`,
      base_url: "https://api.openai.com/v1",
      api_key: "",
      model: "gpt-4o-mini",
      keep_alive: "",
      disable_thinking: false,
      output_lang: "auto"
    };
    setConfig((prev) => ({
      ...activateProfile(prev, [...prev.profiles, nextProfile], nextProfile)
    }));
    setModels([]);
    setModelsStatus(null);
    setSettingsError(null);
  };

  const handleDeleteActiveProfile = () => {
    if (config.profiles.length <= 1) return;
    const remaining = config.profiles.filter((p) => p.id !== config.active_profile_id);
    const fallback = remaining[0];
    if (!fallback) return;
    setConfig((prev) => activateProfile(prev, remaining, fallback));
    setModels([]);
    setModelsStatus(null);
    setSettingsError(null);
  };

  const handleFetchModels = async () => {
    setLoadingModels(true);
    setModelsStatus(null);
    setSettingsError(null);
    const activeId = config.active_profile_id;
    try {
      const list = await invoke<string[]>("list_models", { config });
      setModels(list);
      if (list.length === 0) {
        setModelsStatus("已连通服务，但未发现可用模型");
      } else {
        setModelsStatus(`已加载 ${list.length} 个模型`);
        if (!list.includes(config.model)) {
          setConfig((prev) => {
            if (prev.active_profile_id !== activeId) return prev;
            const nextProfiles = prev.profiles.map((p) =>
              p.id === activeId ? { ...p, model: list[0] } : p
            );
            const updated = nextProfiles.find((p) => p.id === activeId);
            return updated
              ? { ...prev, ...profileTopLevelFields(updated), profiles: nextProfiles }
              : prev;
          });
        }
      }
    } catch (err) {
      setSettingsError(errorMessage(err));
    } finally {
      setLoadingModels(false);
    }
  };

  const handleScanLocalModels = async () => {
    setScanningModels(true);
    setModelScanStatus(null);
    setModelScanNotice(null);
    setSettingsError(null);
    try {
      const services = await invoke<DiscoveredService[]>("scan_local_models", {
        profiles: config.profiles
      });
      setLocalServices(services);
      setExpandedNonChat({});
      setModelScanStatus(
        services.length > 0
          ? `发现 ${services.length} 个本地服务`
          : "未发现运行中的本地模型服务，请确认 Ollama / LM Studio 等已启动"
      );
    } catch (err) {
      setSettingsError(errorMessage(err));
    } finally {
      setScanningModels(false);
    }
  };

  const handleUseDiscoveredModel = async (
    service: DiscoveredService,
    modelId: string
  ) => {
    const prev = configRef.current;
    const serviceUrl = normalizeBaseUrl(service.base_url);
    const existing = prev.profiles.find(
      (p) => normalizeBaseUrl(p.base_url) === serviceUrl
    );

    let nextProfiles: ModelProfile[];
    let target: ModelProfile;
    if (existing) {
      target = {
        ...existing,
        model: modelId,
        api_key: !existing.api_key && service.api_key ? service.api_key : existing.api_key
      };
      nextProfiles = prev.profiles.map((p) =>
        p.id === existing.id ? target : p
      );
    } else {
      target = {
        id: `local-${service.provider}-${Date.now()}`,
        name: service.label,
        base_url: service.base_url,
        api_key: service.api_key,
        model: modelId,
        keep_alive: service.keep_alive,
        disable_thinking: true,
        output_lang: "auto"
      };
      nextProfiles = [...prev.profiles, target];
    }

    const nextConfig = activateProfile(prev, nextProfiles, target);
    configRef.current = nextConfig;
    setConfig(nextConfig);
    setSettingsError(null);
    try {
      await onPersistConfig(nextConfig);
      setModelScanNotice(`已启用 ${service.label} · ${modelId}`);
    } catch (err) {
      setSettingsError(errorMessage(err));
    }
  };

  const runSttScan = useCallback(
    async (manual = false) => {
      setSttScanLoading(true);
      setSettingsError(null);
      setSttScanStatus("正在扫描本机语音服务、已部署模型与已安装离线模型...");
      if (manual) {
        setSttNotice(null);
        const scanDirs = parseScanDirs(scanDirsText);
        const nextConfig: ModelConfig = {
          ...configRef.current,
          stt: { ...(configRef.current.stt ?? DEFAULT_STT_CONFIG), scan_dirs: scanDirs }
        };
        configRef.current = nextConfig;
        setConfig(nextConfig);
      }
      try {
        const result = await invoke<SttScanResult>("scan_local_stt", {
          config: configRef.current
        });
        setSttScan(result);
        const localCount = (result.discovered_local_engines ?? []).length;
        const serviceCount = result.detected_services.length;
        const readyCount = result.managed_engines.filter((e) => e.ready).length;
        const time = new Date().toLocaleTimeString("zh-CN", { hour12: false });
        if (localCount > 0 || serviceCount > 0 || readyCount > 0) {
          setSttScanStatus(
            `扫描完成 (${time})：发现 ${localCount} 个本机已部署模型、${serviceCount} 个运行中语音服务、${readyCount} 个已装内置模型`
          );
        } else {
          setSttScanStatus(
            `扫描完成 (${time})：未检测到本机已部署模型、运行中语音服务或已装内置模型，可填写额外目录重扫或直接在下方一键下载启用`
          );
        }
      } catch (err) {
        setSttScanStatus(null);
        setSettingsError(errorMessage(err));
      } finally {
        setSttScanLoading(false);
      }
    },
    [scanDirsText, setConfig, setSettingsError]
  );

  useEffect(() => {
    if (activeTab !== "stt" || sttAutoScannedRef.current) return;
    sttAutoScannedRef.current = true;
    void runSttScan();
  }, [activeTab, runSttScan]);

  const updateStt = (patch: Partial<SttConfig>) => {
    setConfig((prev) => ({
      ...prev,
      stt: { ...(prev.stt ?? DEFAULT_STT_CONFIG), ...patch }
    }));
  };

  const persistSttSettings = async (
    patch: Partial<SttConfig>,
    successMessage: string
  ) => {
    const prev = configRef.current;
    const next: ModelConfig = {
      ...prev,
      stt: { ...(prev.stt ?? DEFAULT_STT_CONFIG), ...patch }
    };
    configRef.current = next;
    setConfig(next);
    setSettingsError(null);
    try {
      await onPersistConfig(next);
      setSttNotice(successMessage);
      onRefreshSttStatus?.();
      return true;
    } catch (err) {
      setSettingsError(errorMessage(err));
      return false;
    }
  };

  const handleUseSttService = async (
    service: SttScanResult["detected_services"][number]
  ) => {
    await persistSttSettings(
      {
        engine: "openai-compat",
        base_url: service.base_url,
        model: service.model,
        enabled: true
      },
      `已接入语音服务 ${service.label}`
    );
  };

  const handleInstallSttEngine = async (engine: ManagedSttEngine) => {
    if (installingRef.current || !engine.platform_supported) return;
    installingRef.current = true;
    setInstallingId(engine.id);
    setSettingsError(null);
    setSttNotice(null);
    setDownloadProgress({
      engineId: engine.id,
      percent: 0,
      stage: "准备中",
      message: "正在准备下载..."
    });

    const channel = new Channel<SttDownloadEvent>();
    channel.onmessage = (message) => {
      if (message.event === "Stage") {
        setDownloadProgress((prev) => ({
          engineId: engine.id,
          percent: prev?.engineId === engine.id ? prev.percent : 0,
          stage: message.data,
          message: message.data
        }));
      } else if (message.event === "Progress") {
        const percent = clampPercent(message.data.percent);
        setDownloadProgress({
          engineId: engine.id,
          percent,
          stage: "下载中",
          message: message.data.message || `已下载 ${Math.round(percent)}%`
        });
      } else if (message.event === "Done") {
        setDownloadProgress((prev) => ({
          engineId: engine.id,
          percent: 100,
          stage: "完成",
          message: prev?.engineId === engine.id ? "下载完成，正在启用..." : "下载完成"
        }));
      } else if (message.event === "Error") {
        setDownloadProgress((prev) => ({
          engineId: engine.id,
          percent: prev?.engineId === engine.id ? prev.percent : 0,
          stage: "出错",
          message: message.data
        }));
      }
    };

    try {
      const result = await invoke<SttScanResult>("install_stt_engine", {
        engineId: engine.id,
        useCnMirror: (configRef.current.stt ?? DEFAULT_STT_CONFIG).use_cn_mirror,
        onEvent: channel
      });
      setSttScan(result);
      await persistSttSettings(
        { engine: engine.id as SttEngine, enabled: true },
        `已下载并启用 ${engine.name}`
      );
      setDownloadProgress((prev) =>
        prev?.engineId === engine.id
          ? { ...prev, percent: 100, stage: "完成", message: "下载并启用完成" }
          : prev
      );
    } catch (err) {
      const message = errorMessage(err);
      setSettingsError(message);
      setDownloadProgress((prev) =>
        prev?.engineId === engine.id
          ? { ...prev, stage: "未完成", message: `下载未完成：${message}` }
          : prev
      );
    } finally {
      installingRef.current = false;
      setInstallingId(null);
    }
  };

  const handleCancelSttInstall = async () => {
    try {
      await invoke("cancel_stt_install");
      setDownloadProgress((prev) =>
        prev ? { ...prev, message: "正在取消下载..." } : prev
      );
    } catch (err) {
      setSettingsError(errorMessage(err));
    }
  };

  const handleRemoveSttEngine = async (engine: ManagedSttEngine) => {
    setRemovingId(engine.id);
    setSettingsError(null);
    try {
      await invoke("remove_stt_engine", { engineId: engine.id });
      await runSttScan();
      onRefreshSttStatus?.();
      setSttNotice(`${engine.name} 已卸载`);
    } catch (err) {
      setSettingsError(errorMessage(err));
    } finally {
      setRemovingId(null);
    }
  };

  const toggleRecordingHotkey = () => {
    if (recordingHotkey) {
      setRecordingHotkey(false);
      setHotkeyPreview("");
    } else {
      setHotkeyPreview("请直接按下组合键（Esc 取消）...");
      setRecordingHotkey(true);
    }
  };

  const switchTab = (tab: SettingsTab) => {
    if (tab !== "general" && recordingHotkey) {
      setRecordingHotkey(false);
      setHotkeyPreview("");
    }
    setActiveTab(tab);
  };

  const handleCancel = () => {
    setRecordingHotkey(false);
    setHotkeyPreview("");
    onCancel();
  };

  const handleSave = async () => {
    setSaving(true);
    setRecordingHotkey(false);
    setHotkeyPreview("");
    try {
      if (autostartSupported && autostartEnabled !== savedAutostartEnabled) {
        const next = await invoke<AutostartStatus>("set_autostart", {
          enabled: autostartEnabled
        });
        setAutostartSupported(next.supported);
        setAutostartEnabled(next.enabled);
        setSavedAutostartEnabled(next.enabled);
      }
      await onSave();
    } catch (err) {
      setSettingsError(errorMessage(err));
    } finally {
      setSaving(false);
    }
  };

  const activeProfile =
    config.profiles.find((p) => p.id === config.active_profile_id) ??
    config.profiles[0];

  const matchedManagedEngine = sttScan?.managed_engines.find(
    (engine) => engine.id === stt.engine
  );
  const engineStatusLabel =
    stt.engine === "local-discovered" && stt.local_dir?.trim()
      ? `当前引擎：本机已部署 (${dirBasename(stt.local_dir)})`
      : matchedManagedEngine
        ? `当前引擎：${matchedManagedEngine.name}${matchedManagedEngine.ready ? "（已就绪）" : "（未就绪）"}`
        : `当前引擎：${ENGINE_LABELS[stt.engine] ?? stt.engine}`;

  return (
    <div className="settings-panel">
      {settingsError && <div className="error">{settingsError}</div>}

      <div className="settings-tabs" style={{ display: "flex", gap: 6 }}>
        <button
          type="button"
          className={`tab-btn ${activeTab === "model" ? "active" : ""}`}
          onClick={() => switchTab("model")}
        >
          模型配置
        </button>
        <button
          type="button"
          className={`tab-btn ${activeTab === "stt" ? "active" : ""}`}
          onClick={() => switchTab("stt")}
        >
          语音转文字
        </button>
        <button
          type="button"
          className={`tab-btn ${activeTab === "general" ? "active" : ""}`}
          onClick={() => switchTab("general")}
        >
          通用设置
        </button>
      </div>

      {activeTab === "model" && (
        <>
          <div className="scan-box field">
            <div className="field-header">
              <span>本地模型自动扫描</span>
              <button
                type="button"
                className="btn mini primary"
                disabled={scanningModels}
                onClick={handleScanLocalModels}
              >
                {scanningModels ? "扫描中..." : "扫描本地模型"}
              </button>
            </div>
            {modelScanStatus && <span className="status-text">{modelScanStatus}</span>}
            {modelScanNotice && <span className="hint-ok">{modelScanNotice}</span>}

            {localServices.map((service) => {
              const chatModels = service.models.filter((m) => m.is_chat_model);
              const otherModels = service.models.filter((m) => !m.is_chat_model);
              const showOther = Boolean(expandedNonChat[service.id]);
              const visibleModels = showOther
                ? [...chatModels, ...otherModels]
                : chatModels;

              return (
                <div key={service.id} className="scan-item">
                  <div className="field-header">
                    <span>{service.label}</span>
                    <span className="status-text" title={service.base_url}>
                      {service.base_url}
                    </span>
                  </div>
                  {service.models.length === 0 ? (
                    <span className="status-text">未检测到已下载的模型</span>
                  ) : (
                    <>
                      <div className="model-chips">
                        {visibleModels.map((model) => (
                          <div key={model.id} className="model-chip">
                            <span>
                              {model.id}
                              {model.size_label ? ` (${model.size_label})` : ""}
                            </span>
                            <button
                              type="button"
                              className="btn mini"
                              onClick={() =>
                                void handleUseDiscoveredModel(service, model.id)
                              }
                            >
                              一键选用
                            </button>
                          </div>
                        ))}
                      </div>
                      {otherModels.length > 0 && (
                        <div className="preset-row">
                          <button
                            type="button"
                            className="preset-btn"
                            onClick={() =>
                              setExpandedNonChat((prev) => ({
                                ...prev,
                                [service.id]: !prev[service.id]
                              }))
                            }
                          >
                            {showOther
                              ? `收起非对话模型 (${otherModels.length})`
                              : `显示其他非对话模型 (${otherModels.length})`}
                          </button>
                        </div>
                      )}
                    </>
                  )}
                </div>
              );
            })}
          </div>

          <div className="field">
            <div className="field-header">
              <span>模型配置方案（各方案独立保存 URL 与 API Key）</span>
              <div className="actions">
                <button
                  type="button"
                  className="btn mini"
                  onClick={handleAddProfile}
                >
                  + 新建方案
                </button>
                {config.profiles.length > 1 && (
                  <button
                    type="button"
                    className="btn mini"
                    onClick={handleDeleteActiveProfile}
                  >
                    删除当前
                  </button>
                )}
              </div>
            </div>
            <div className="preset-row">
              {config.profiles.map((profile) => (
                <button
                  key={profile.id}
                  type="button"
                  className={`preset-btn ${profile.id === config.active_profile_id ? "active" : ""}`}
                  onClick={() => selectProfile(profile.id)}
                >
                  {profile.name}
                </button>
              ))}
            </div>
          </div>

          <div className="field-row">
            <label className="field" style={{ maxWidth: 165 }}>
              <span>方案名称</span>
              <input
                className="field-input"
                value={activeProfile?.name ?? ""}
                onChange={(e) => updateActiveProfile({ name: e.target.value })}
              />
            </label>
            <label className="field">
              <span>API Base URL</span>
              <input
                className="field-input"
                value={config.base_url}
                onChange={(e) => updateActiveProfile({ base_url: e.target.value })}
                placeholder="http://127.0.0.1:11434/v1"
              />
            </label>
            <label className="field" style={{ maxWidth: 145 }}>
              <span>API Key</span>
              <input
                type="password"
                className="field-input"
                value={config.api_key}
                onChange={(e) => updateActiveProfile({ api_key: e.target.value })}
                placeholder="云端服务必填"
              />
            </label>
          </div>

          <div className="field-row">
            <div className="field">
              <div className="field-header">
                <span>模型名称（可点右侧测试并自动拉取列表）</span>
                <button
                  type="button"
                  className="btn mini"
                  disabled={loadingModels}
                  onClick={() => void handleFetchModels()}
                >
                  {loadingModels ? "拉取中..." : "刷新/测试连接"}
                </button>
              </div>
              <input
                className="field-input"
                list="available-models"
                value={config.model}
                onChange={(e) => updateActiveProfile({ model: e.target.value })}
                placeholder="例如 qwen3.5-9b:8k"
              />
              <datalist id="available-models">
                {models.map((model) => (
                  <option key={model} value={model} />
                ))}
              </datalist>
              {modelsStatus && <span className="hint-ok">{modelsStatus}</span>}
            </div>

            <label className="field" style={{ maxWidth: 135 }}>
              <span>Keep-Alive (Ollama)</span>
              <input
                className="field-input"
                value={config.keep_alive}
                onChange={(e) => updateActiveProfile({ keep_alive: e.target.value })}
                placeholder="云端API可留空"
              />
            </label>
          </div>

          <label className="checkbox-field">
            <input
              type="checkbox"
              checked={config.disable_thinking}
              onChange={(e) =>
                updateActiveProfile({ disable_thinking: e.target.checked })
              }
            />
            <span>关闭思考链（适配本地 Ollama / Strata Qwen3·4 并过滤 &lt;think&gt;）</span>
          </label>

          <label className="field">
            <span>该方案默认输出语言（切换方案时自动生效）</span>
            <select
              className="field-input"
              value={config.output_lang ?? "auto"}
              onChange={(e) =>
                updateActiveProfile({
                  output_lang: e.target.value as OutputLanguage
                })
              }
            >
              <option value="auto">自动（跟随输入语言）</option>
              <option value="en">强制英文（EN，适合 Muse 等英文偏强模型）</option>
              <option value="zh">强制简体中文（中）</option>
            </select>
          </label>
        </>
      )}

      {activeTab === "stt" && (
        <>
          <div className="scan-box field">
            <div className="field-row">
              <button
                type="button"
                className="btn mini primary"
                disabled={sttScanLoading}
                onClick={() => void runSttScan(true)}
              >
                {sttScanLoading ? "扫描中..." : "扫描本地语音"}
              </button>
              <label className="checkbox-field">
                <input
                  type="checkbox"
                  checked={stt.use_cn_mirror}
                  onChange={(e) => updateStt({ use_cn_mirror: e.target.checked })}
                />
                <span>国内镜像加速（推荐）</span>
              </label>
            </div>
            <label className="field" style={{ marginTop: 6, marginBottom: 6 }}>
              <span className="status-text">额外扫描目录</span>
              <input
                className="field-input"
                value={scanDirsText}
                onChange={(e) => setScanDirsText(e.target.value)}
                onBlur={() =>
                  updateStt({ scan_dirs: parseScanDirs(scanDirsText) })
                }
                placeholder="可选，如 K:\\AI-Models（多个目录用分号分隔）"
              />
            </label>
            <div className="field-header">
              <span className="stt-engine-badge preset-btn active">
                {engineStatusLabel}
              </span>
              {!stt.enabled && <span className="status-text">（语音功能已停用）</span>}
            </div>
            {sttScanStatus && <span className="status-text">{sttScanStatus}</span>}
            {sttNotice && <span className="hint-ok">{sttNotice}</span>}
          </div>

          {sttScan && sttScan.detected_services.length > 0 && (
            <div className="field">
              <div className="field-header">
                <span>已检测到的本地语音服务</span>
              </div>
              {sttScan.detected_services.map((service, index) => (
                <div key={`${service.base_url}-${index}`} className="stt-card scan-item">
                  <div className="field-header">
                    <strong>{service.label}</strong>
                    <span className="preset-btn active">{service.api_type}</span>
                  </div>
                  <span className="status-text">
                    {service.base_url} · 模型：{service.model}
                  </span>
                  <div className="preset-row">
                    <button
                      type="button"
                      className="btn mini primary"
                      disabled={installingId !== null}
                      onClick={() => void handleUseSttService(service)}
                    >
                      一键接入
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}

          {sttScan &&
            (sttScan.discovered_local_engines?.length ?? 0) > 0 && (
              <div className="field">
                <div className="field-header">
                  <span>已检测到的本机已部署语音模型（免下载直接使用）</span>
                </div>
                {(sttScan.discovered_local_engines ?? []).map((item) => {
                  const isUsing =
                    stt.engine === "local-discovered" &&
                    stt.enabled &&
                    normalizePath(stt.local_dir ?? "") ===
                      normalizePath(item.dir);

                  return (
                    <div key={item.id} className="stt-card scan-item">
                      <div className="field-header">
                        <div className="actions">
                          <strong>{item.name}</strong>
                          <span className="badge-rec">已部署</span>
                        </div>
                      </div>
                      <span className="status-text">{item.detail}</span>
                      <small className="status-text" title={item.dir}>
                        {item.dir}
                      </small>
                      <div className="preset-row">
                        {isUsing ? (
                          <span className="hint-ok">当前使用中</span>
                        ) : (
                          <button
                            type="button"
                            className="btn mini primary"
                            onClick={() =>
                              void persistSttSettings(
                                {
                                  engine: "local-discovered",
                                  local_kind: item.kind,
                                  local_dir: item.dir,
                                  enabled: true
                                },
                                `已选用本机模型 ${item.name}`
                              )
                            }
                          >
                            一键选用
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}

          <div className="field">
            <div className="field-header">
              <span>推荐本地离线模型（一键下载并启用）</span>
            </div>
            {sttScanLoading && !sttScan && (
              <span className="status-text">正在检测本地离线语音引擎...</span>
            )}
            {sttScan && sttScan.managed_engines.length === 0 && (
              <span className="status-text">当前平台暂无可自动管理的离线语音引擎</span>
            )}
            {sttScan?.managed_engines.map((engine) => {
              const isCurrent = stt.engine === engine.id;
              const progress =
                downloadProgress?.engineId === engine.id ? downloadProgress : null;
              const isInstallingThis = installingId === engine.id;

              return (
                <div key={engine.id} className="stt-card scan-item">
                  <div className="field-header">
                    <div className="actions">
                      <strong>{engine.name}</strong>
                      {engine.recommended ? (
                        <span className="badge-rec">默认推荐</span>
                      ) : engine.id === "whisper-local" ? (
                        <span className="badge-alt">多语种备选</span>
                      ) : null}
                    </div>
                    <span className="status-text">{engine.size_label}</span>
                  </div>
                  <span className="status-text">{engine.description}</span>
                  {engine.install_dir && (
                    <small className="status-text" title={engine.install_dir}>
                      安装位置：{engine.install_dir}
                    </small>
                  )}

                  {!engine.platform_supported && (
                    <span className="error">
                      自动下载仅支持 Windows x64，可改用本地 STT 服务或自定义接口。
                    </span>
                  )}

                  {(isInstallingThis || progress) && (
                    <div className="field">
                      <div className="progress-track">
                        <div
                          className="progress-fill"
                          style={{ width: `${progress?.percent ?? 0}%` }}
                        />
                      </div>
                      <div className="field-header">
                        <span className="status-text">{progress?.message}</span>
                        <span className="status-text">
                          {Math.round(progress?.percent ?? 0)}%
                        </span>
                      </div>
                    </div>
                  )}

                  {engine.ready ? (
                    <div className="field-header">
                      <span className="hint-ok">
                        {isCurrent && stt.enabled ? "当前使用中" : "已就绪"}
                      </span>
                      <div className="actions">
                        {!isCurrent && (
                          <button
                            type="button"
                            className="btn mini primary"
                            disabled={installingId !== null || removingId !== null}
                            onClick={() =>
                              void persistSttSettings(
                                {
                                  engine: engine.id as SttEngine,
                                  enabled: true
                                },
                                `已启用 ${engine.name}`
                              )
                            }
                          >
                            启用
                          </button>
                        )}
                        <button
                          type="button"
                          className="btn mini danger"
                          disabled={
                            installingId !== null ||
                            removingId !== null ||
                            !engine.installed
                          }
                          onClick={() => void handleRemoveSttEngine(engine)}
                        >
                          {removingId === engine.id ? "卸载中..." : "卸载"}
                        </button>
                      </div>
                    </div>
                  ) : (
                    <div className="actions">
                      <button
                        type="button"
                        className="btn mini primary"
                        disabled={
                          !engine.platform_supported || installingId !== null
                        }
                        onClick={() => void handleInstallSttEngine(engine)}
                      >
                        {isInstallingThis ? "下载中..." : "一键下载并启用"}
                      </button>
                      {isInstallingThis && (
                        <button
                          type="button"
                          className="btn mini danger"
                          onClick={() => void handleCancelSttInstall()}
                        >
                          取消
                        </button>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>

          <div className="field">
            <div className="field-header">
              <span>识别偏好与自定义接口</span>
            </div>
            <label className="field">
              <span>识别语言</span>
              <select
                className="field-input"
                value={stt.language}
                onChange={(e) =>
                  updateStt({ language: e.target.value as SttLanguage })
                }
              >
                <option value="auto">自动检测 (auto)</option>
                <option value="zh">中文 (zh)</option>
                <option value="en">English (en)</option>
              </select>
            </label>
            <label className="checkbox-field">
              <input
                type="checkbox"
                checked={stt.enabled}
                onChange={(e) => updateStt({ enabled: e.target.checked })}
              />
              <span>启用语音转文字功能</span>
            </label>
            <label className="checkbox-field">
              <input
                type="checkbox"
                checked={stt.auto_enhance}
                onChange={(e) => updateStt({ auto_enhance: e.target.checked })}
              />
              <span>语音转写完成后自动开始增强</span>
            </label>

            <details>
              <summary className="checkbox-field">
                自定义 OpenAI 兼容语音接口
              </summary>
              <div className="field" style={{ marginTop: 8 }}>
                <label className="field">
                  <span>识别引擎</span>
                  <select
                    className="field-input"
                    value={stt.engine}
                    onChange={(e) =>
                      updateStt({ engine: e.target.value as SttEngine })
                    }
                  >
                    <option value="auto">自动选择 (auto)</option>
                    <option value="sensevoice-local">
                      SenseVoice 本地离线 (sensevoice-local)
                    </option>
                    <option value="whisper-local">
                      Whisper 本地离线 (whisper-local)
                    </option>
                    <option value="local-discovered">
                      本机已部署模型 (local-discovered)
                    </option>
                    <option value="openai-compat">
                      OpenAI 兼容接口 (openai-compat)
                    </option>
                  </select>
                </label>
                <label className="field">
                  <span>API Base URL</span>
                  <input
                    className="field-input"
                    value={stt.base_url}
                    onChange={(e) => updateStt({ base_url: e.target.value })}
                    placeholder="http://127.0.0.1:8000/v1"
                  />
                </label>
                <label className="field">
                  <span>模型</span>
                  <input
                    className="field-input"
                    value={stt.model}
                    onChange={(e) => updateStt({ model: e.target.value })}
                    placeholder="whisper-1"
                  />
                </label>
                <label className="field">
                  <span>API Key</span>
                  <input
                    type="password"
                    className="field-input"
                    value={stt.api_key}
                    onChange={(e) => updateStt({ api_key: e.target.value })}
                    placeholder="本地服务可留空"
                  />
                </label>
              </div>
            </details>
          </div>
        </>
      )}

      {activeTab === "general" && (
        <>
          <div className="field">
            <div className="field-header">
              <span>全局快捷键（点击录制或点选常用组合）</span>
              <button
                type="button"
                className={`btn mini ${recordingHotkey ? "danger" : "primary"}`}
                onClick={toggleRecordingHotkey}
              >
                {recordingHotkey ? "取消录制" : "按键录制"}
              </button>
            </div>
            <div
              className={`hotkey-recorder ${recordingHotkey ? "recording" : ""}`}
              onClick={() => {
                if (!recordingHotkey) toggleRecordingHotkey();
              }}
              title="点击后直接按下目标组合键"
            >
              <span>{recordingHotkey ? hotkeyPreview : config.hotkey || "未设置"}</span>
              <span className="hotkey-tip">
                {recordingHotkey ? "按下组合键确认 · Esc 取消" : "点击录制"}
              </span>
            </div>
            <div className="preset-row">
              {HOTKEY_PRESETS.map((preset) => (
                <button
                  key={preset}
                  type="button"
                  className={`preset-btn ${config.hotkey === preset ? "active" : ""}`}
                  onClick={() => {
                    setRecordingHotkey(false);
                    setHotkeyPreview("");
                    setSettingsError(null);
                    setConfig((prev) => ({ ...prev, hotkey: preset }));
                  }}
                >
                  {preset}
                </button>
              ))}
            </div>
          </div>

          <label className="checkbox-field">
            <input
              type="checkbox"
              checked={config.auto_read_clipboard}
              onChange={(e) =>
                setConfig((prev) => ({
                  ...prev,
                  auto_read_clipboard: e.target.checked
                }))
              }
            />
            <span>热键唤起且输入框为空时，自动读取剪贴板文本</span>
          </label>

          {autostartSupported && (
            <label className="checkbox-field">
              <input
                type="checkbox"
                checked={autostartEnabled}
                onChange={(e) => setAutostartEnabled(e.target.checked)}
              />
              <span>开机自动启动（随 Windows 登录静默启动到托盘）</span>
            </label>
          )}
        </>
      )}

      <div className="settings-footer">
        <button type="button" className="btn" onClick={handleCancel}>
          取消
        </button>
        <button
          type="button"
          className="btn primary"
          disabled={saving}
          onClick={() => void handleSave()}
        >
          {saving ? "保存中..." : "保存配置"}
        </button>
      </div>
    </div>
  );
}

export default SettingsPanel;
