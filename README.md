# Prompt Booster (Tauri 2)

轻量级跨平台（Windows / macOS / Linux）后台常驻提示词增强器，基于 Tauri 2 + React + Rust 构建，默认对接本地 Ollama / LM Studio / OpenAI 兼容接口。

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

- **后台常驻与快速唤起**：默认静默驻留系统托盘（支持左键点击切换窗口），按下全局快捷键（默认 `Alt+Shift+Space`）秒级弹出悬浮窗并自动聚焦输入框；若热键冲突会友好提示并支持在设置面板中录制或一键切换快捷键。
- **3 套 Agent 专用模式**：支持 `Tab` 键在 **Agent 任务**、**编程 Agent** 与 **极简精炼** 三种模式间切换。
- **极速本地流式增强**：通过 Tauri 2 `Channel` 实时逐字推送，支持 **UTF-8 字节级 SSE 缓冲防截断**、生成中途点击 **停止** 立即取消后端请求，以及针对 Qwen3/Qwen3.5 的 **关闭思考链（`reasoning_effort: "none"` + `<think>` 过滤）** 开关。
- **本地直连与模型发现**：面向本地回环地址自动禁用代理避免被系统代理挂起，面向 Ollama 默认携带 `keep_alive`（默认 `30m`）；设置面板支持一键拉取 `/v1/models` 测试连接并选择模型。

## 本地开发与打包

1. 安装 Node.js 18+、Rust 工具链（`rustup default stable`）以及 Ollama（如 `ollama pull qwen3.5-9b:latest`）。
2. 在 `prompt-booster` 目录安装依赖（若未安装过）：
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
