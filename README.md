# Prompt Booster (Tauri 2)

轻量级跨平台（Windows / macOS / Linux）后台常驻提示词增强器，基于 Tauri 2 + React + Rust 构建，支持本地推理引擎（Ollama / Strata Qwen4 / LM Studio）与主流云端 OpenAI 兼容厂商 API（DeepSeek / 通义千问 / 智谱 / 硅基流动等）。

## 工作区目录结构

```text
f:\提示词增强软件\
├── docs\              # 方案设计文档
├── release\           # 已构建好的 Windows 成品（绿色 .exe、NSIS 安装包、MSI 安装包）
└── prompt-booster\    # 源码工程根目录
    ├── src\           # React + TypeScript 前端
    ├── src-tauri\     # Rust 后端与 Tauri 2 配置
    └── scripts\       # Windows MSVC 编译环境自动注入脚本
```

## 核心特性

- **后台常驻与快速唤起**：默认静默驻留系统托盘（支持左键点击切换窗口），按下全局快捷键（默认 `Alt+Shift+Space`）秒级弹出悬浮窗并自动聚焦输入框；支持在设置面板中直接按键录制快捷键或一键切换预设。
- **多模型方案与厂商预设**：内置 **本地 Ollama (`qwen3.5-9b:8k`)**、**本地 Strata (`qwen4-35b-a3b-compact`)**、**DeepSeek**、**通义千问**、**智谱 BigModel**、**硅基流动** 等 6 套方案及自定义方案，各方案独立保存 URL 与 API Key，并可在主窗口底栏一键秒切。
- **本地大模型自动扫描与一键选用**：一键并发探测本机 Ollama（含模型体积）、LM Studio、Strata、llama.cpp / vLLM / LocalAI 及自定义本地回环端口，自动过滤折叠非对话模型，点一下即可创建/更新并激活对应 Profile。
- **本地语音转文字（全离线 / 自动发现 / 一键下载）**：
  - 支持在悬浮窗中点击「语音」或按 `Alt+R` 录音转写，支持「转写后自动开始增强」；
  - 自动扫描本机已部署的本地语音模型目录（支持 `FunASR GGUF / SenseVoice-Small`、`Qwen3-ASR`、`sherpa-onnx`、`whisper.cpp`，支持自定义额外扫描目录）及本机运行中的 OpenAI 兼容 / `whisper-server` 语音服务，扫到即可一键免下载接入；
  - 未部署时内置两款适合普通纯 CPU 电脑的轻量推荐模型一键下载并启用（默认推荐 `SenseVoiceSmall INT8` 约 189 MB，多语种备选 `whisper.cpp small-q5_1` 约 199 MB，支持国内镜像加速与进度/取消控制）。
- **中↔英双向提示词转换与方案级语言记忆**：
  - 支持给每个模型 Profile 独立记住默认输出语言（`自动 / EN / 中`）——比如切到 Muse 1.5 等英文偏强模型自动切为强制英文输出，并同步使用纯英文系统提示词与英文结构标题，一步直接生成高质量英文提示词；
  - 输入区与输出区均内置紧凑的 **「译英 / 译中 / 还原」** 保真翻译按钮，严格保留 Markdown、代码块、文件路径、参数与占位符原样不翻，并可随时一键还原原文。
- **三标签页紧凑设置面板**：设置页拆分为「模型配置 / 语音转文字 / 通用设置」，在 `640×420` 紧凑悬浮窗内清晰易用。
- **Windows 安装版开机自启（默认不勾选）**：NSIS 安装向导完成页提供「开机自动启动」选项（默认不勾选，支持中英文界面），与「通用设置」中的开关通过 `HKCU\...\Run` 注册表双向实时同步；正常卸载自动清理注册表项（覆盖升级保留原设置），绿色便携版自动隐藏并禁用该选项。
- **3 套 Agent 专用模式与防误答约束**：支持 `Tab` 键在 **Agent 任务**、**编程 Agent** 与 **极简精炼** 三种模式间切换；通过 `<user_input>` 隔离包裹防止模型对问句型需求直接“答非所问”。
- **极速流式与全本地思考链适配**：通过 Tauri 2 `Channel` 实时逐字推送，支持 UTF-8 字节级 SSE 缓冲、随时点击「停止」中止后端流；所有本地回环端点自动直连（绕过系统代理）并支持关闭 Qwen3/4 思考链（`reasoning_effort: "none"` + `<think>` 流式过滤）。

## 本地开发与打包

1. 安装 Node.js 18+、Rust 工具链（`rustup default stable`）以及本地模型服务（如 Ollama 或 Strata）。
2. 在 `prompt-booster` 目录安装依赖：
   ```bash
   npm install
   ```
3. 启动开发调试（Windows 普通 PowerShell 下会自动加载 VS 2022 BuildTools 环境）：
   ```bash
   npm run tauri dev
   ```
   - 默认按 `Alt+Shift+Space` 唤起/隐藏悬浮窗；Linux Wayland 请在系统快捷键中绑定 `prompt-booster --toggle`。
4. 重新打包发行版：
   ```bash
   npm run tauri build
   ```
