---
description: LogPilot 项目技术栈、macOS 与 Windows 双端兼容规范及核心开发约定
---

# LogPilot 项目开发规则

LogPilot 是一款面向 Java 线上报错场景的本地桌面智能诊断助手，核心原则是**本地高性能解析与脱敏、精准源码/DDL 上下文关联、流式 AI 诊断输出**。

## 1. 技术栈与目录结构

### 前端（`src/`）
- **框架与语言**：Vue 3 (`<script setup lang="ts">`) + TypeScript 5.6 + Vite 6
- **样式与主题**：Tailwind CSS 3（`darkMode: "class"`）+ 自定义亮/暗双色样式（`src/style.css`）
- **图标与渲染**：`lucide-vue-next`、`marked`
- **桌面桥接**：`@tauri-apps/api` v2、`@tauri-apps/plugin-dialog` v2
- **目录约定**：
  - `src/api/tauri.ts`：所有 Tauri `invoke` / `Channel` 与对话框调用封装
  - `src/types/index.ts`：与 Rust 后端 `camelCase` 结构体一一对应的 TypeScript 类型
  - `src/components/`：UI 组件（`LogDropZone.vue`、`ErrorClusterList.vue`、`DiagnosisPanel.vue`、`SettingsModal.vue`、`ModelSelect.vue`、`CaseDrawer.vue`）
  - `src/constants/`、`src/utils/`：模型预设列表与主题工具

### 后端（`src-tauri/`）
- **框架与运行时**：Rust (edition 2021) + Tauri v2 + Tokio (`full`)
- **核心依赖**：`reqwest`（`json` + `stream`）、`futures-util`、`serde` / `serde_json`、`regex`、`ignore`、`thiserror`
- **目录约定**：
  - `src-tauri/src/lib.rs`：Tauri 命令注册、窗口初始化与入口
  - `src-tauri/src/models.rs`：前后端共享数据模型（统一 `#[serde(rename_all = "camelCase")]`）
  - `src-tauri/src/log_parser.rs`：大日志流式解析与异常堆栈聚合
  - `src-tauri/src/sanitizer.rs`：本地敏感信息脱敏引擎
  - `src-tauri/src/code_locator.rs` & `ddl_matcher.rs`：本地 Java 源码与 MyBatis/DDL 匹配
  - `src-tauri/src/llm_client.rs`：OpenAI 兼容接口（`/chat/completions`、`/models`）、SSE 流式解码与 SQL 只读护栏
  - `src-tauri/src/store.rs`：本机配置与历史案例库持久化

---

## 2. macOS 与 Windows 双端兼容规范（强制）

任何窗口、文件系统、文本解析、交互与构建相关改动，**必须同时兼容 macOS 与 Windows**：

1. **一体化标题栏与窗口控制**
   - **macOS**：通过 `src-tauri/tauri.conf.json` 的 `"titleBarStyle": "Overlay"` + `"hiddenTitle": true` 隐藏原生标题文字并保留红黄绿交通灯；前端顶栏在 macOS 下保留左侧避让间距（`pl-20`）。
   - **Windows**：在 `src-tauri/src/lib.rs` 的 `setup` 中使用 `#[cfg(target_os = "windows")]` 调用 `window.set_decorations(false)` 去除冗余原生标题栏；前端检测 Windows 平台时在顶栏最右侧渲染原生风格的最小化 / 最大化还原 / 关闭按钮，并监听窗口尺寸变化同步状态。
   - **拖拽与权限**：顶栏空白区统一使用 `data-tauri-drag-region`（非交互子容器加 `pointer-events-none`），新增窗口操作时必须同步更新 `src-tauri/capabilities/default.json` 中的 `core:window:allow-*` 权限。

2. **路径、目录与换行符**
   - Rust 侧处理文件路径一律使用 `std::path::Path` / `PathBuf` 与 `.join()`，禁止硬编码 `/` 或 `\` 拼接路径，也禁止假设路径分隔符单一。
   - 本机持久化目录一律通过 `app.path().app_data_dir()` 获取，禁止写死 `~/...` 或盘符路径。
   - 解析日志、Java 源码、SQL/DDL 及 HTTP SSE 响应时，必须同时兼容 LF（`\n`）、CRLF（`\r\n`）及 UTF-8 BOM（`\u{FEFF}`）。

3. **条件编译与前端环境兜底**
   - 平台专属 Rust 逻辑必须使用 `#[cfg(target_os = "macos")]` / `#[cfg(target_os = "windows")]` 隔离，并确保在另一平台编译时无未使用变量/导入警告。
   - 前端调用 Tauri 窗口或事件 API 时需做好 `try / catch` 兜底，保证纯浏览器预览模式（`npm run dev`）不报错。

---

## 3. 核心工程规范与质量红线

1. **流式 UTF-8 编码安全**
   - 读取大模型 SSE 字节流时，严禁对单个网络字节分片直接调用 `String::from_utf8_lossy`；必须先在字节缓冲中按 `0x0A`（`\n`）切出完整行，再按行做 UTF-8 解码，防止中文/Emoji 跨分片截断产生 `` 乱码。

2. **配置模型向后兼容**
   - 向 `AppConfig` 添加新字段时，Rust 侧必须标注 `#[serde(default)]` 或 `#[serde(default = "...")]`，确保用户旧版 `config.json` 能平滑升级不丢失已有配置。

3. **深色 / 浅色双主题同步维护**
   - 新增或修改任何界面元素时，必须同时兼顾浅色模式与 `dark:` 深色模式（包括文字对比度、边框、输入框、下拉弹层、语义状态徽章及 Markdown 排版），禁止只写死深色样式。

4. **数据安全与只读护栏**
   - 原始日志、本地工程源码与敏感字段仅留存本机；发往大模型的堆栈必须经过 `sanitizer.rs` 脱敏。
   - 诊断报告中的核查 SQL 必须经过 `verify_sql_read_only` 校验，拦截非只读语句。

---

## 4. 提交前必检命令

修改代码后应根据改动范围执行对应校验，确保零报错：

- **Rust 单元测试与编译检查**：
  ```bash
  cargo test --manifest-path src-tauri/Cargo.toml
  ```
- **前端 TypeScript 类型检查与构建**：
  ```bash
  npm run build
  ```
