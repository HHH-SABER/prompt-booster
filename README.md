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
