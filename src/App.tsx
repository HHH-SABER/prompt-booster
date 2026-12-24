import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { writeText, readText } from "@tauri-apps/plugin-clipboard-manager";
import { useEnhanceStream } from "./hooks/useEnhanceStream";
import { SettingsPanel } from "./components/SettingsPanel";
import { AudioRecorder } from "./utils/audioRecorder";
import {
  DEFAULT_CONFIG,
  DEFAULT_PROFILES,
  DEFAULT_STT_CONFIG,
  type EnhanceMode,
  type ModelConfig,
  type SettingsTab,
  type SttScanResult
} from "./types";

const MODES: { id: EnhanceMode; label: string }[] = [
  { id: "agent", label: "Agent 任务" },
  { id: "coding", label: "编程 Agent" },
  { id: "concise", label: "极简精炼" }
];

function normalizeConfig(loaded: Partial<ModelConfig>): ModelConfig {
  const profiles =
    Array.isArray(loaded.profiles) && loaded.profiles.length > 0
      ? loaded.profiles
      : DEFAULT_PROFILES;
  const activeId = loaded.active_profile_id || profiles[0].id;
  return {
    ...DEFAULT_CONFIG,
    ...loaded,
    active_profile_id: activeId,
    profiles,
    stt: {
      ...DEFAULT_STT_CONFIG,
      ...(loaded.stt ?? {}),
      local_dir: typeof loaded.stt?.local_dir === "string" ? loaded.stt.local_dir : "",
      local_kind:
        typeof loaded.stt?.local_kind === "string" ? loaded.stt.local_kind : "",
      scan_dirs: Array.isArray(loaded.stt?.scan_dirs)
        ? loaded.stt.scan_dirs
        : []
    }
  };
}

function errorMessage(err: unknown): string {
  if (typeof err === "string" && err.trim()) return err;
  if (err instanceof Error && err.message) return err.message;
  return String(err);
}

function formatVoiceSeconds(seconds: number): string {
  const safe = Math.max(0, Math.floor(seconds));
  return `${Math.floor(safe / 60)}:${String(safe % 60).padStart(2, "0")}`;
}

export default function App() {
  const [input, setInput] = useState("");
  const [mode, setMode] = useState<EnhanceMode>("agent");
  const [config, setConfig] = useState<ModelConfig>(DEFAULT_CONFIG);
  const [showSettings, setShowSettings] = useState(false);
  const [settingsTab, setSettingsTab] = useState<SettingsTab>("model");
  const [recordingHotkey, setRecordingHotkey] = useState(false);
  const [hotkeyPreview, setHotkeyPreview] = useState("");
  const [shortcutWarning, setShortcutWarning] = useState<string | null>(null);
  const [settingsError, setSettingsError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const [voiceState, setVoiceState] = useState<"idle" | "recording" | "transcribing">(
    "idle"
  );
  const [voiceSeconds, setVoiceSeconds] = useState(0);
  const [voiceHint, setVoiceHint] = useState<string | null>(null);
  const [sttReady, setSttReady] = useState<boolean | null>(null);
  const [sttGuideOpen, setSttGuideOpen] = useState(false);

  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const configRef = useRef(config);
  const inputRef = useRef(input);
  const modeRef = useRef(mode);
  const sttReadyRef = useRef(sttReady);
  const recorderRef = useRef<AudioRecorder | null>(null);
  const voiceStateRef = useRef<"idle" | "recording" | "transcribing">("idle");
  const voiceStartingRef = useRef(false);
  const mountedRef = useRef(true);
  configRef.current = config;
  inputRef.current = input;
  modeRef.current = mode;
  sttReadyRef.current = sttReady;

  const { output, loading, error, enhance, cancel, reset } = useEnhanceStream();

  const getRecorder = (): AudioRecorder => {
    if (!recorderRef.current) {
      recorderRef.current = new AudioRecorder();
    }
    return recorderRef.current;
  };

  const refreshSttStatus = useCallback(async () => {
    try {
      const result = await invoke<SttScanResult>("scan_local_stt", {
        config: configRef.current
      });
      const cfg = configRef.current;
      const ready =
        result.managed_engines.some((e) => e.ready) ||
        (result.discovered_local_engines?.length ?? 0) > 0 ||
        result.detected_services.length > 0 ||
        (cfg.stt.engine === "local-discovered" &&
          Boolean(cfg.stt.local_dir?.trim())) ||
        (cfg.stt.engine === "openai-compat" &&
          Boolean(cfg.stt.base_url?.trim()));
      setSttReady(ready);
      sttReadyRef.current = ready;
      return ready;
    } catch {
      setSttReady(null);
      sttReadyRef.current = null;
      return null;
    }
  }, []);

  const cancelVoiceRecording = useCallback(() => {
    if (recorderRef.current?.isRecording()) {
      recorderRef.current.cancel();
    }
    if (voiceStateRef.current === "recording") {
      voiceStateRef.current = "idle";
      setVoiceState("idle");
      setVoiceSeconds(0);
    }
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    invoke<ModelConfig>("load_config")
      .then((loaded) => {
        const next = normalizeConfig(loaded);
        configRef.current = next;
        setConfig(next);
      })
      .catch(() => {})
      .finally(() => {
        void refreshSttStatus();
      });
    invoke<string | null>("get_shortcut_warning")
      .then((warn) => {
        if (warn) setShortcutWarning(warn);
      })
      .catch(() => {});

    return () => {
      mountedRef.current = false;
      recorderRef.current?.cancel();
      recorderRef.current = null;
      voiceStateRef.current = "idle";
    };
  }, [refreshSttStatus]);

  useEffect(() => {
    const unlistenPromise = listen("window-shown", async () => {
      setTimeout(() => textareaRef.current?.focus(), 20);
      if (configRef.current.auto_read_clipboard && !inputRef.current.trim()) {
        try {
          const text = await readText();
          if (text && text.trim()) {
            setInput(text.trim());
          }
        } catch {}
      }
    });
    return () => {
      unlistenPromise.then((unlisten) => unlisten());
    };
  }, []);

  useEffect(() => {
    if (voiceState !== "recording") return;
    const timer = window.setInterval(() => {
      setVoiceSeconds((prev) => prev + 1);
    }, 1000);
    return () => window.clearInterval(timer);
  }, [voiceState]);

  const toggleVoiceRecording = async () => {
    if (voiceStateRef.current === "transcribing" || voiceStartingRef.current) {
      return;
    }

    if (voiceStateRef.current === "recording") {
      voiceStateRef.current = "transcribing";
      setVoiceState("transcribing");
      try {
        const { wavBase64 } = await getRecorder().stop();
        const activeConfig = configRef.current;
        const text = await invoke<string>("transcribe_audio", {
          wavBase64,
          config: activeConfig
        });
        const trimmedText = text.trim();
        if (trimmedText) {
          const prevInput = inputRef.current.trimEnd();
          const nextInput = prevInput
            ? `${prevInput}\n${trimmedText}`
            : trimmedText;
          setInput(nextInput);
          inputRef.current = nextInput;
          setVoiceHint(null);
          setSttGuideOpen(false);
          if ((activeConfig.stt?.engine ?? "auto") === "auto") {
            setSttReady(true);
            sttReadyRef.current = true;
          }
          textareaRef.current?.focus();
          if (activeConfig.stt?.auto_enhance) {
            void enhance(nextInput, modeRef.current, configRef.current);
          }
        } else {
          setVoiceHint("未识别到有效语音内容，请靠近麦克风后重试");
        }
      } catch (err) {
        const message = errorMessage(err);
        if (message.includes("未检测到可用本地语音模型")) {
          setSttReady(false);
          sttReadyRef.current = false;
          setVoiceHint(null);
          setSttGuideOpen(true);
        } else {
          setVoiceHint(message);
        }
      } finally {
        voiceStateRef.current = "idle";
        setVoiceState("idle");
        setVoiceSeconds(0);
      }
      return;
    }

    const sttCfg = configRef.current.stt ?? DEFAULT_STT_CONFIG;
    if (sttReadyRef.current === false && sttCfg.engine === "auto") {
      setVoiceHint(null);
      setSttGuideOpen(true);
      void refreshSttStatus();
      return;
    }

    voiceStartingRef.current = true;
    setVoiceHint(null);
    setSttGuideOpen(false);
    try {
      const recorder = getRecorder();
      await recorder.start();
      if (!mountedRef.current) {
        recorder.cancel();
        return;
      }
      voiceStateRef.current = "recording";
      setVoiceState("recording");
      setVoiceSeconds(0);
    } catch (err) {
      if (mountedRef.current) {
        setVoiceHint(errorMessage(err));
      }
    } finally {
      voiceStartingRef.current = false;
    }
  };

  const toggleVoiceRef = useRef(toggleVoiceRecording);
  toggleVoiceRef.current = toggleVoiceRecording;

  const closeSettings = useCallback(() => {
    setRecordingHotkey(false);
    setHotkeyPreview("");
    setShowSettings(false);
    setSettingsError(null);
    void refreshSttStatus();
  }, [refreshSttStatus]);

  const openSettings = (tab?: SettingsTab) => {
    if (tab) setSettingsTab(tab);
    setSettingsError(null);
    setRecordingHotkey(false);
    setHotkeyPreview("");
    setShowSettings(true);
  };

  useEffect(() => {
    const onKeyDown = async (e: KeyboardEvent) => {
      if (recordingHotkey) return;
      if (e.key === "Escape") {
        if (showSettings) {
          closeSettings();
          return;
        }
        cancelVoiceRecording();
        reset();
        await invoke("hide_window");
      } else if (
        e.altKey &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.shiftKey &&
        e.code === "KeyR" &&
        !e.repeat &&
        !showSettings
      ) {
        e.preventDefault();
        void toggleVoiceRef.current();
      } else if (
        e.key === "Tab" &&
        !showSettings &&
        !e.shiftKey &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey
      ) {
        e.preventDefault();
        setMode((prev) => {
          const idx = MODES.findIndex((m) => m.id === prev);
          return MODES[(idx + 1) % MODES.length].id;
        });
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [reset, showSettings, recordingHotkey, closeSettings, cancelVoiceRecording]);

  const selectProfile = (profileId: string, persist = false) => {
    const target = config.profiles.find((p) => p.id === profileId);
    if (!target) return;
    const nextConfig: ModelConfig = {
      ...config,
      active_profile_id: target.id,
      base_url: target.base_url,
      api_key: target.api_key,
      model: target.model,
      keep_alive: target.keep_alive,
      disable_thinking: target.disable_thinking
    };
    setConfig(nextConfig);
    setSettingsError(null);
    if (persist) {
      invoke("save_config", { config: nextConfig }).catch(() => {});
    }
  };

  const handleImportClipboard = async () => {
    try {
      const text = await readText();
      if (text) setInput(text);
      textareaRef.current?.focus();
    } catch {}
  };

  const handleCopyOnly = async () => {
    if (!output) return;
    await writeText(output);
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  };

  const handleCopyAndHide = async () => {
    if (!output) return;
    await writeText(output);
    cancelVoiceRecording();
    await invoke("hide_window");
  };

  const handleClear = () => {
    setInput("");
    setVoiceHint(null);
    reset();
    textareaRef.current?.focus();
  };

  const handlePersistConfig = async (next: ModelConfig): Promise<void> => {
    configRef.current = next;
    setConfig(next);
    await invoke("save_config", { config: next });
  };

  const handleSaveConfig = async () => {
    setSettingsError(null);
    setRecordingHotkey(false);
    setHotkeyPreview("");
    await invoke("save_config", { config: configRef.current });
    setShortcutWarning(null);
    setShowSettings(false);
    void refreshSttStatus();
  };

  return (
    <div className="shell">
      <div className="topbar" data-tauri-drag-region>
        <div className="modes">
          {MODES.map((m) => (
            <button
              key={m.id}
              className={`mode-btn ${mode === m.id ? "active" : ""}`}
              onClick={() => {
                setMode(m.id);
                if (showSettings) {
                  closeSettings();
                }
              }}
            >
              {m.label}
            </button>
          ))}
        </div>
        <div className="actions">
          {!showSettings && (
            <button className="btn" onClick={handleImportClipboard}>
              读剪贴板
            </button>
          )}
          <button
            className="btn"
            onClick={() => {
              if (showSettings) {
                closeSettings();
              } else {
                openSettings();
              }
            }}
          >
            {showSettings ? "返回" : "设置"}
          </button>
          <button
            className="btn icon-btn"
            title="隐藏到托盘 (Esc)"
            onClick={async () => {
              cancelVoiceRecording();
              await invoke("hide_window");
            }}
          >
            ×
          </button>
        </div>
      </div>

      {shortcutWarning && !showSettings && (
        <div className="warning-banner">
          <span>{shortcutWarning}</span>
          <div className="actions">
            <button
              className="btn mini"
              onClick={() => openSettings("general")}
            >
              去修改
            </button>
            <button className="btn mini" onClick={() => setShortcutWarning(null)}>
              忽略
            </button>
          </div>
        </div>
      )}

      {sttGuideOpen && !showSettings && (
        <div className="warning-banner">
          <span>未检测到可用本地语音模型</span>
          <div className="actions">
            <button
              className="btn mini primary"
              onClick={() => {
                setSttGuideOpen(false);
                openSettings("stt");
              }}
            >
              一键去下载/扫描
            </button>
            <button
              className="btn mini"
              onClick={() => setSttGuideOpen(false)}
            >
              忽略
            </button>
          </div>
        </div>
      )}

      {showSettings ? (
        <SettingsPanel
          config={config}
          setConfig={setConfig}
          initialTab={settingsTab}
          onSave={handleSaveConfig}
          onCancel={closeSettings}
          onPersistConfig={handlePersistConfig}
          settingsError={settingsError}
          setSettingsError={setSettingsError}
          recordingHotkey={recordingHotkey}
          setRecordingHotkey={setRecordingHotkey}
          hotkeyPreview={hotkeyPreview}
          setHotkeyPreview={setHotkeyPreview}
          onRefreshSttStatus={() => {
            void refreshSttStatus();
          }}
        />
      ) : (
        <>
          <textarea
            ref={textareaRef}
            className="input-box"
            autoFocus
            placeholder="输入粗糙需求，按 Ctrl+Enter 增强为 Agent 可执行指令..."
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
                e.preventDefault();
                enhance(input, mode, config);
              }
            }}
          />
          {voiceHint && (
            <div className="voice-hint">
              <span>{voiceHint}</span>
              <button
                type="button"
                className="voice-hint-close"
                title="关闭提示"
                onClick={() => setVoiceHint(null)}
              >
                ×
              </button>
            </div>
          )}
          {error && <div className="error">连接失败：{error}</div>}
          <div className="preview">
            {output || (loading ? "本地/云端模型流式增强中..." : "增强结果将在这里实时流式呈现")}
          </div>
          <div className="footer">
            <div className="footer-left">
              <select
                className="profile-select"
                value={config.active_profile_id}
                onChange={(e) => selectProfile(e.target.value, true)}
                title={`当前接口: ${config.base_url} · 热键: ${config.hotkey}`}
              >
                {config.profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} ({p.model})
                  </option>
                ))}
              </select>
              <span className="status-text" title={`热键: ${config.hotkey}`}>
                {config.hotkey} · Ctrl+Enter 增强 · Alt+R 语音
              </span>
            </div>
            <div className="actions">
              <button
                type="button"
                className={`mic-btn ${voiceState === "recording" ? "recording" : ""}`}
                disabled={voiceState === "transcribing"}
                data-stt-ready={
                  sttReady === null ? undefined : sttReady ? "ready" : "missing"
                }
                title={
                  voiceState === "recording"
                    ? "停止录音并转写 (Alt+R)"
                    : voiceState === "transcribing"
                      ? "正在转写语音..."
                      : "语音输入 (Alt+R)"
                }
                onClick={() => void toggleVoiceRecording()}
              >
                {voiceState === "recording"
                  ? `停止 ${formatVoiceSeconds(voiceSeconds)}`
                  : voiceState === "transcribing"
                    ? "转写中..."
                    : "语音"}
              </button>
              {(input || output || error) && !loading && (
                <button className="btn" onClick={handleClear}>
                  清空
                </button>
              )}
              {loading ? (
                <button className="btn danger" onClick={cancel}>
                  停止
                </button>
              ) : (
                <button
                  className="btn primary"
                  disabled={!input.trim()}
                  onClick={() => enhance(input, mode, config)}
                >
                  增强
                </button>
              )}
              <button className="btn" disabled={!output} onClick={handleCopyOnly}>
                {copied ? "已复制" : "复制"}
              </button>
              <button className="btn" disabled={!output} onClick={handleCopyAndHide}>
                复制并隐藏
              </button>
            </div>
          </div>
        </>
      )}
    </div>
  );
}
