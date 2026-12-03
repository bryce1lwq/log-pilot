# LogPilot — Java 线上报错智能诊断助手

基于 **Tauri v2 + Rust（厚后端）+ Vue 3（薄前端）** 构建的跨平台轻量桌面工具，专为 Java 研发、测试与交付团队解决大日志排障与线上异常归因痛点。

## 核心能力
- **百 MB 级大日志高速流式解析（Rust）**：采用 `BufReader` 逐行流式扫描 + Java 多行堆栈状态机 + 业务栈帧指纹聚合，低内存、零卡顿。
- **本地敏感信息自动脱敏（Rust）**：本机自动识别并替换手机号、身份证、银行卡、IP、Bearer/JWT Token 与密钥字段，源码与原始日志不离机。
- **本地 Java 源码与表 DDL 自动关联（Rust）**：自动索引本地工程目录，精准提取出错行前后源码与关联 MyBatis Mapper XML，并从 `schema.sql` 匹配关联表结构。
- **流式 AI 诊断与 SQL 只读安全护栏**：支持 DeepSeek / OpenAI / 本地 Ollama 等兼容接口（留空 API Key 自动启用内置离线演示模式），强制校验生成的核查 SQL 仅限只读 `SELECT`。
- **内置一键演示样例**：点击「一键演示样例」自动生成 Java 演示工程、`schema.sql` 与 7.5 万行线上模拟日志，开箱即可完整体验。

## 快速启动

```bash
# 1. 安装前端依赖
npm install

# 2. 启动 Tauri 桌面端开发模式
npm run tauri dev

# 3. 打包生产安装包
npm run tauri build
```

## 运行 Rust 核心单元测试

```bash
cd src-tauri
cargo test
```
