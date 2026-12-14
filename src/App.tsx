import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { writeText, readText } from "@tauri-apps/plugin-clipboard-manager";
import { useEnhanceStream } from "./hooks/useEnhanceStream";
import {
  DEFAULT_CONFIG,
  DEFAULT_PROFILES,
  type EnhanceMode,
  type ModelConfig,
  type ModelProfile
} from "./types";

const MODES: { id: EnhanceMode; label: string }[] = [
  { id: "agent", label: "Agent 任务" },
  { id: "coding", label: "编程 Agent" },
  { id: "concise", label: "极简精炼" }
];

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
      preview: mods.length > 0 ? `${mods.join("+")}+...` : "请按下组合键（如 Alt+Shift+Space）"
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
    profiles
  };
}

export default function App() {
  const [input, setInput] = useState("");
  const [mode, setMode] = useState<EnhanceMode>("agent");
  const [config, setConfig] = useState<ModelConfig>(DEFAULT_CONFIG);
  const [showSettings, setShowSettings] = useState(false);
  const [recordingHotkey, setRecordingHotkey] = useState(false);
  const [hotkeyPreview, setHotkeyPreview] = useState("");
  const [shortcutWarning, setShortcutWarning] = useState<string | null>(null);
  const [settingsError, setSettingsError] = useState<string | null>(null);
  const [models, setModels] = useState<string[]>([]);
  const [modelsStatus, setModelsStatus] = useState<string | null>(null);
  const [loadingModels, setLoadingModels] = useState(false);
  const [copied, setCopied] = useState(false);

  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const configRef = useRef(config);
  const inputRef = useRef(input);
  configRef.current = config;
  inputRef.current = input;

  const { output, loading, error, enhance, cancel, reset } = useEnhanceStream();

  useEffect(() => {
    invoke<ModelConfig>("load_config")
      .then((loaded) => setConfig(normalizeConfig(loaded)))
      .catch(() => {});
    invoke<string | null>("get_shortcut_warning")
      .then((warn) => {
        if (warn) setShortcutWarning(warn);
      })
      .catch(() => {});
  }, []);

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
  }, [recordingHotkey]);

  useEffect(() => {
    const onKeyDown = async (e: KeyboardEvent) => {
      if (recordingHotkey) return;
      if (e.key === "Escape") {
        if (showSettings) {
          setShowSettings(false);
          setSettingsError(null);
          return;
        }
        reset();
        await invoke("hide_window");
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
  }, [reset, showSettings, recordingHotkey]);

  const activeProfile =
    config.profiles.find((p) => p.id === config.active_profile_id) ?? config.profiles[0];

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
    setModels([]);
    setModelsStatus(null);
    setSettingsError(null);
    if (persist) {
      invoke("save_config", { config: nextConfig }).catch(() => {});
    }
  };

  const updateActiveProfile = (patch: Partial<ModelProfile>) => {
    setConfig((prev) => {
      const nextProfiles = prev.profiles.map((p) =>
        p.id === prev.active_profile_id ? { ...p, ...patch } : p
      );
      return {
        ...prev,
        ...("base_url" in patch ? { base_url: patch.base_url! } : {}),
        ...("api_key" in patch ? { api_key: patch.api_key! } : {}),
        ...("model" in patch ? { model: patch.model! } : {}),
        ...("keep_alive" in patch ? { keep_alive: patch.keep_alive! } : {}),
        ...("disable_thinking" in patch ? { disable_thinking: patch.disable_thinking! } : {}),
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
      disable_thinking: false
    };
    setConfig((prev) => ({
      ...prev,
      active_profile_id: id,
      base_url: nextProfile.base_url,
      api_key: nextProfile.api_key,
      model: nextProfile.model,
      keep_alive: nextProfile.keep_alive,
      disable_thinking: nextProfile.disable_thinking,
      profiles: [...prev.profiles, nextProfile]
    }));
    setModels([]);
    setModelsStatus(null);
    setSettingsError(null);
  };

  const handleDeleteActiveProfile = () => {
    if (config.profiles.length <= 1) return;
    const remaining = config.profiles.filter((p) => p.id !== config.active_profile_id);
    const fallback = remaining[0];
    setConfig((prev) => ({
      ...prev,
      active_profile_id: fallback.id,
      base_url: fallback.base_url,
      api_key: fallback.api_key,
      model: fallback.model,
      keep_alive: fallback.keep_alive,
      disable_thinking: fallback.disable_thinking,
      profiles: remaining
    }));
    setModels([]);
    setModelsStatus(null);
    setSettingsError(null);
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
    await invoke("hide_window");
  };

  const handleClear = () => {
    setInput("");
    reset();
    textareaRef.current?.focus();
  };

  const handleFetchModels = async () => {
    setLoadingModels(true);
    setModelsStatus(null);
    setSettingsError(null);
    try {
      const list = await invoke<string[]>("list_models", { config });
      setModels(list);
      if (list.length === 0) {
        setModelsStatus("已连通服务，但未发现可用模型");
      } else {
        setModelsStatus(`已加载 ${list.length} 个模型`);
        if (!list.includes(config.model)) {
          updateActiveProfile({ model: list[0] });
        }
      }
    } catch (err) {
      setSettingsError(typeof err === "string" ? err : String(err));
    } finally {
      setLoadingModels(false);
    }
  };

  const handleSaveConfig = async () => {
    setSettingsError(null);
    setRecordingHotkey(false);
    try {
      await invoke("save_config", { config });
      setShortcutWarning(null);
      setShowSettings(false);
    } catch (err) {
      setSettingsError(typeof err === "string" ? err : String(err));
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
                  setRecordingHotkey(false);
                  setShowSettings(false);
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
              setSettingsError(null);
              setRecordingHotkey(false);
              setShowSettings((v) => !v);
            }}
          >
            {showSettings ? "返回" : "设置"}
          </button>
          <button
            className="btn icon-btn"
            title="隐藏到托盘 (Esc)"
            onClick={() => invoke("hide_window")}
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
              onClick={() => {
                setSettingsError(null);
                setShowSettings(true);
              }}
            >
              去修改
            </button>
            <button className="btn mini" onClick={() => setShortcutWarning(null)}>
              忽略
            </button>
          </div>
        </div>
      )}

      {showSettings ? (
        <div className="settings-panel">
          {settingsError && <div className="error">{settingsError}</div>}

          <div className="field">
            <div className="field-header">
              <span>模型配置方案（各方案独立保存 URL 与 API Key）</span>
              <div className="actions">
                <button type="button" className="btn mini" onClick={handleAddProfile}>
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
              {config.profiles.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  className={`preset-btn ${p.id === config.active_profile_id ? "active" : ""}`}
                  onClick={() => selectProfile(p.id, false)}
                >
                  {p.name}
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
                  className="btn mini"
                  disabled={loadingModels}
                  onClick={handleFetchModels}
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
                {models.map((m) => (
                  <option key={m} value={m} />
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
              <span>
                {recordingHotkey ? hotkeyPreview : config.hotkey || "未设置"}
              </span>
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
                    setConfig({ ...config, hotkey: preset });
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
              checked={config.disable_thinking}
              onChange={(e) => updateActiveProfile({ disable_thinking: e.target.checked })}
            />
            <span>关闭思考链（适配本地 Ollama / Strata Qwen3·4 并过滤 &lt;think&gt;）</span>
          </label>

          <label className="checkbox-field">
            <input
              type="checkbox"
              checked={config.auto_read_clipboard}
              onChange={(e) => setConfig({ ...config, auto_read_clipboard: e.target.checked })}
            />
            <span>热键唤起且输入框为空时，自动读取剪贴板文本</span>
          </label>

          <div className="settings-footer">
            <button
              className="btn"
              onClick={() => {
                setRecordingHotkey(false);
                setShowSettings(false);
              }}
            >
              取消
            </button>
            <button className="btn primary" onClick={handleSaveConfig}>
              保存配置
            </button>
          </div>
        </div>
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
                {config.hotkey} · Ctrl+Enter 增强 · Esc 隐藏
              </span>
            </div>
            <div className="actions">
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
