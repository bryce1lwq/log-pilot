use crate::models::{
    AppConfig, ChatMessage, ErrorCluster, LlmModelsResult, LlmTestResult, LogScanResult,
    PreparedContext, SqlGuardReport, StreamChunkEvent, TraceTimelineSummary,
};
use crate::sanitizer;
use futures_util::StreamExt;
use regex::Regex;
use serde_json::json;
use std::error::Error as StdError;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

static SQL_BLOCK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)```sql\s*(.*?)```").unwrap());

static FORBIDDEN_SQL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(INSERT|UPDATE|DELETE|DROP|ALTER|TRUNCATE|CREATE|REPLACE|GRANT|REVOKE|MERGE|CALL|EXEC)\b")
        .unwrap()
});

pub fn verify_sql_read_only(markdown: &str) -> SqlGuardReport {
    let mut total_sql_blocks = 0usize;
    let mut blocked_statements = Vec::new();
    let mut safe_sqls = Vec::new();

    for caps in SQL_BLOCK_RE.captures_iter(markdown) {
        let block = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
        if block.is_empty() {
            continue;
        }
        total_sql_blocks += 1;

        for raw_stmt in block.split(';') {
            let cleaned = strip_sql_comments(raw_stmt);
            let trimmed = cleaned.trim();
            if trimmed.is_empty() {
                continue;
            }
            let upper = trimmed.to_uppercase();
            let starts_read_only = upper.starts_with("SELECT")
                || upper.starts_with("WITH")
                || upper.starts_with("SHOW")
                || upper.starts_with("EXPLAIN")
                || upper.starts_with("DESC");

            if !starts_read_only || FORBIDDEN_SQL_RE.is_match(trimmed) {
                blocked_statements.push(trimmed.to_string());
            } else {
                safe_sqls.push(format!("{trimmed};"));
            }
        }
    }

    SqlGuardReport {
        total_sql_blocks,
        all_read_only: blocked_statements.is_empty(),
        blocked_statements,
        safe_sqls,
    }
}

fn strip_sql_comments(sql: &str) -> String {
    let mut out = String::new();
    for line in sql.lines() {
        let without_line_comment = line.split("--").next().unwrap_or(line);
        out.push_str(without_line_comment);
        out.push('\n');
    }
    out
}

pub const DEFAULT_SYSTEM_PROMPT: &str = r#"你是资深 Java 架构师与政企财务/业务系统线上排障专家。
请严格基于用户提供的【已脱敏报错堆栈】、【本地 Java 源码片段】、【关联表 DDL】以及【历史排障案例】进行精准归因，禁止脱离上下文胡乱猜测。

请使用清晰的中文 Markdown，按以下 4 个章节输出：
## 1. 业务现象与报错解读
用 2-3 句话向非技术人员解释出了什么问题、发生在什么业务环节。

## 2. Top 3 根因假设（按概率排序）
逐条列出最可能的根因，必须引用具体的 Java 类名、方法名和行号，说明为什么会触发该异常。

## 3. 只读核查 SQL（严格仅限 SELECT）
给出 1-2 条可直接用于排查脏数据或缺失配置的只读 SQL（使用 ```sql 代码块），严禁出现任何 UPDATE/DELETE/INSERT/ALTER/DROP 语句，必要字段用占位符如 ':bill_id' 标明。

## 4. 修复建议与现场回复话术
- **代码/配置修复建议**：给出简洁可落地的防御性代码或配置检查项。
- **给现场交付/用户的回复话术**：一段可直接复制发到工单或沟通群的专业、温和回复。"#;

pub fn build_prompt(
    cluster: &ErrorCluster,
    ctx: &PreparedContext,
    custom_prompt: &str,
) -> (String, String) {
    let trimmed_custom = custom_prompt.trim();
    let system_prompt = if trimmed_custom.is_empty() {
        DEFAULT_SYSTEM_PROMPT.to_string()
    } else {
        trimmed_custom.to_string()
    };

    let mut user_prompt = format!(
        "### 异常摘要\n- 异常类型：{}\n- 异常信息：{}\n- 聚合出现次数：{} 次（时间范围：{} ~ {}）\n- TraceId 样本：{}\n\n### 已脱敏报错堆栈\n```text\n{}\n```\n",
        cluster.exception_type,
        cluster.message,
        cluster.count,
        cluster.first_seen,
        cluster.last_seen,
        cluster.sample_trace_id.as_deref().unwrap_or("无"),
        ctx.sanitized.sanitized_text
    );

    if !ctx.code_snippets.is_empty() {
        user_prompt.push_str("\n### 自动定位到的本地 Java 源码片段\n");
        for snippet in &ctx.code_snippets {
            user_prompt.push_str(&format!(
                "#### {} (第 {} 行附近，文件：{})\n```java\n{}\n```\n",
                snippet.class_name, snippet.target_line, snippet.file_path, snippet.code
            ));
            if let Some(xml) = &snippet.mapper_xml_snippet {
                user_prompt.push_str(&format!(
                    "关联 MyBatis Mapper XML：\n```xml\n{}\n```\n",
                    xml
                ));
            }
        }
    }

    if !ctx.ddl_matches.is_empty() {
        user_prompt.push_str("\n### 关联数据库表结构（DDL）\n");
        for ddl in &ctx.ddl_matches {
            user_prompt.push_str(&format!("```sql\n{}\n```\n", ddl.ddl));
        }
    }

    if !ctx.related_cases.is_empty() {
        user_prompt.push_str("\n### 历史相似排障案例参考\n");
        for case in &ctx.related_cases {
            user_prompt.push_str(&format!(
                "- 历史异常：{} | 根因摘要：{} | 核查 SQL：{}",
                case.exception_type, case.root_cause, case.verify_sql
            ));
            if !case.note.trim().is_empty() {
                user_prompt.push_str(&format!(" | 人工补充结论：{}", case.note.trim()));
            }
            user_prompt.push('\n');
        }
    }

    (system_prompt, user_prompt)
}

pub fn resolve_chat_completions_endpoint(raw_base: &str) -> Result<String, String> {
    let trimmed = raw_base.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("API Base URL 不能为空".to_string());
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("API Base URL 必须以 http:// 或 https:// 开头".to_string());
    }
    if trimmed.ends_with("/chat/completions") {
        return Ok(trimmed.to_string());
    }
    let after_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    if !after_scheme.contains('/') {
        Ok(format!("{trimmed}/v1/chat/completions"))
    } else {
        Ok(format!("{trimmed}/chat/completions"))
    }
}

pub fn resolve_models_endpoint(raw_base: &str) -> Result<String, String> {
    let trimmed = raw_base.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("API Base URL 不能为空".to_string());
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("API Base URL 必须以 http:// 或 https:// 开头".to_string());
    }
    if trimmed.ends_with("/models") {
        return Ok(trimmed.to_string());
    }
    if let Some(prefix) = trimmed.strip_suffix("/chat/completions") {
        return Ok(format!("{prefix}/models"));
    }
    let after_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);
    if !after_scheme.contains('/') {
        Ok(format!("{trimmed}/v1/models"))
    } else {
        Ok(format!("{trimmed}/models"))
    }
}

fn parse_model_ids(v: &serde_json::Value) -> Vec<String> {
    let mut models = Vec::new();
    let mut push_item = |item: &serde_json::Value| {
        let id = item
            .as_str()
            .or_else(|| item.get("id").and_then(|x| x.as_str()))
            .or_else(|| item.get("name").and_then(|x| x.as_str()));
        if let Some(raw) = id {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && !models.iter().any(|m| m == trimmed) {
                models.push(trimmed.to_string());
            }
        }
    };

    if let Some(arr) = v.get("data").and_then(|d| d.as_array()) {
        for item in arr {
            push_item(item);
        }
    } else if let Some(arr) = v.get("models").and_then(|d| d.as_array()) {
        for item in arr {
            push_item(item);
        }
    } else if let Some(arr) = v.as_array() {
        for item in arr {
            push_item(item);
        }
    }

    models.sort_by(|a, b| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()));
    models
}

struct SseLineBuffer {
    bytes: Vec<u8>,
}

impl SseLineBuffer {
    fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    fn push_chunk(&mut self, chunk: &[u8]) -> Vec<String> {
        self.bytes.extend_from_slice(chunk);
        let mut lines = Vec::new();
        let mut start = 0usize;

        for (idx, &b) in self.bytes.iter().enumerate() {
            if b == b'\n' {
                let mut slice = &self.bytes[start..idx];
                if let Some(stripped) = slice.strip_suffix(b"\r") {
                    slice = stripped;
                }
                lines.push(decode_utf8_line(slice));
                start = idx + 1;
            }
        }

        if start > 0 {
            self.bytes.drain(..start);
        }

        lines
    }

    fn finish(&mut self) -> Option<String> {
        if self.bytes.is_empty() {
            return None;
        }
        let mut slice = self.bytes.as_slice();
        if let Some(stripped) = slice.strip_suffix(b"\r") {
            slice = stripped;
        }
        let line = decode_utf8_line(slice);
        self.bytes.clear();
        if line.trim().is_empty() {
            None
        } else {
            Some(line)
        }
    }
}

fn decode_utf8_line(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn supports_custom_temperature(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    let short = lower.rsplit('/').next().unwrap_or(&lower);
    !(short.starts_with("gpt-5")
        || short.starts_with("o1")
        || short.starts_with("o3")
        || short.starts_with("o4"))
}

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent("LogPilot/0.1.0")
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {}", format_reqwest_error(&e)))
}

fn format_reqwest_error(err: &reqwest::Error) -> String {
    let mut parts = vec![err.to_string()];
    let mut current: Option<&(dyn StdError + 'static)> = err.source();
    while let Some(src) = current {
        let msg = src.to_string();
        if !msg.is_empty() && !parts.iter().any(|p| p == &msg) {
            parts.push(msg);
        }
        current = src.source();
    }
    if err.is_timeout() {
        parts.push("连接或响应超时，请检查网络或代理设置".to_string());
    }
    parts.join(" | 原因: ")
}

fn extract_api_error(v: &serde_json::Value) -> Option<String> {
    if let Some(err) = v.get("error") {
        if let Some(msg) = err.get("message").and_then(|m| m.as_str()) {
            return Some(msg.to_string());
        }
        if let Some(s) = err.as_str() {
            return Some(s.to_string());
        }
        if !err.is_null() {
            return Some(err.to_string());
        }
    }
    None
}

fn extract_content_value(content: &serde_json::Value) -> Option<String> {
    if let Some(s) = content.as_str() {
        return Some(s.to_string());
    }
    if let Some(arr) = content.as_array() {
        let joined: String = arr
            .iter()
            .filter_map(|item| item.get("text").and_then(|t| t.as_str()))
            .collect();
        if !joined.is_empty() {
            return Some(joined);
        }
    }
    None
}

fn is_local_endpoint(url: &str) -> bool {
    url.contains("localhost") || url.contains("127.0.0.1") || url.contains("[::1]")
}

pub async fn list_models(config: &AppConfig) -> Result<LlmModelsResult, String> {
    let endpoint = resolve_models_endpoint(&config.api_base_url)?;
    let api_key = config.api_key.trim();
    if api_key.is_empty() && !is_local_endpoint(&endpoint) {
        return Err("请先填写 API Key 后再拉取远程模型列表".to_string());
    }

    let client = build_http_client(15)?;
    let mut req = client
        .get(&endpoint)
        .header(reqwest::header::ACCEPT, "application/json");

    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("拉取模型列表失败 ({endpoint}): {}", format_reqwest_error(&e)))?;

    let status = resp.status();
    let body_text = resp
        .text()
        .await
        .map_err(|e| format!("读取模型列表响应失败: {}", format_reqwest_error(&e)))?;

    if !status.is_success() {
        let detail = serde_json::from_str::<serde_json::Value>(&body_text)
            .ok()
            .and_then(|v| extract_api_error(&v))
            .unwrap_or_else(|| body_text.chars().take(300).collect());
        return Err(format!("获取模型列表失败 ({status}): {detail}"));
    }

    let v: serde_json::Value = serde_json::from_str(&body_text).map_err(|_| {
        let snippet: String = body_text.chars().take(200).collect();
        format!("模型接口返回了非 JSON 响应: {snippet}")
    })?;

    if let Some(api_err) = extract_api_error(&v) {
        return Err(format!("模型接口返回错误: {api_err}"));
    }

    let models = parse_model_ids(&v);
    if models.is_empty() {
        return Err("接口返回成功，但未找到可用模型列表".to_string());
    }

    Ok(LlmModelsResult { endpoint, models })
}

pub async fn test_connection(config: &AppConfig) -> Result<LlmTestResult, String> {
    let endpoint = resolve_chat_completions_endpoint(&config.api_base_url)?;
    let model = config.model_name.trim();
    if model.is_empty() {
        return Err("Model Name 不能为空".to_string());
    }
    let api_key = config.api_key.trim();
    if api_key.is_empty() && !is_local_endpoint(&endpoint) {
        return Err("API Key 为空（非本地 Ollama 接口需要填写 API Key）".to_string());
    }

    let client = build_http_client(30)?;
    let started = Instant::now();

    let mut req = client
        .post(&endpoint)
        .header(reqwest::header::ACCEPT, "application/json")
        .json(&json!({
            "model": model,
            "messages": [
                { "role": "user", "content": "请仅回复 OK" }
            ]
        }));

    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("请求接口失败 ({endpoint}): {}", format_reqwest_error(&e)))?;

    let status = resp.status();
    let body_text = resp
        .text()
        .await
        .map_err(|e| format!("读取响应失败: {}", format_reqwest_error(&e)))?;
    let latency_ms = started.elapsed().as_millis();

    if !status.is_success() {
        let detail = serde_json::from_str::<serde_json::Value>(&body_text)
            .ok()
            .and_then(|v| extract_api_error(&v))
            .unwrap_or_else(|| body_text.chars().take(300).collect());
        return Err(format!("接口返回异常状态 ({status}): {detail}"));
    }

    let v: serde_json::Value = serde_json::from_str(&body_text).map_err(|_| {
        let snippet: String = body_text.chars().take(200).collect();
        format!("接口返回了非 JSON 响应（请检查 Base URL 是否正确）: {snippet}")
    })?;

    if let Some(api_err) = extract_api_error(&v) {
        return Err(format!("接口返回错误: {api_err}"));
    }

    let reply = extract_content_value(&v["choices"][0]["message"]["content"])
        .or_else(|| extract_content_value(&v["choices"][0]["delta"]["content"]))
        .unwrap_or_default();
    let reply_preview: String = reply.trim().chars().take(80).collect();

    Ok(LlmTestResult {
        ok: true,
        endpoint,
        model: model.to_string(),
        latency_ms,
        reply_preview: if reply_preview.is_empty() {
            "(响应成功，内容为空)".to_string()
        } else {
            reply_preview
        },
        message: format!("连通成功（耗时 {latency_ms} ms）"),
    })
}

pub fn build_followup_messages(
    cluster: &ErrorCluster,
    ctx: &PreparedContext,
    custom_prompt: &str,
    history: &[ChatMessage],
    question: &str,
) -> Vec<serde_json::Value> {
    let (base_system, base_user) = build_prompt(cluster, ctx, custom_prompt);
    let system_prompt = format!(
        "{base_system}\n\n【多轮追问规范】\n- 你正在围绕上述同一异常上下文进行多轮排障追问，请紧密承接之前的分析结论，直接给出针对性、可落地的增量答案，避免重复整篇首轮报告。\n- 若用户要求代码修复，请尽量基于已定位的本地 Java 源码 / Mapper XML 给出清晰的 ```diff 补丁与边界说明。\n- 若用户要求补充或改写排查 SQL，必须严格仅限 SELECT/WITH/SHOW/EXPLAIN/DESC 只读语句，放入 ```sql 代码块中。\n- 若用户要求改写回复话术，请按不同受众给出可直接复制的专业表达。"
    );

    let mut messages = vec![
        json!({ "role": "system", "content": system_prompt }),
        json!({ "role": "user", "content": base_user }),
    ];

    let max_history = 12usize;
    let start_idx = history.len().saturating_sub(max_history);
    for msg in &history[start_idx..] {
        let content = msg.content.trim();
        if content.is_empty() {
            continue;
        }
        let role = match msg.role.trim().to_ascii_lowercase().as_str() {
            "assistant" => "assistant",
            "user" => "user",
            _ => continue,
        };
        messages.push(json!({ "role": role, "content": content }));
    }

    messages.push(json!({ "role": "user", "content": question.trim() }));
    messages
}

pub async fn stream_chat_messages<F>(
    config: &AppConfig,
    messages: Vec<serde_json::Value>,
    mut emit: F,
) -> Result<(), String>
where
    F: FnMut(StreamChunkEvent),
{
    let endpoint = resolve_chat_completions_endpoint(&config.api_base_url)?;
    let model = config.model_name.trim();
    if model.is_empty() {
        return Err("Model Name 不能为空，请在「设置」中填写模型名称".to_string());
    }

    let client = build_http_client(120)?;

    let mut payload = json!({
        "model": model,
        "stream": true,
        "messages": messages
    });
    if supports_custom_temperature(model) {
        payload["temperature"] = json!(0.2);
    }

    let mut req = client
        .post(&endpoint)
        .header(
            reqwest::header::ACCEPT,
            "text/event-stream, application/json",
        )
        .json(&payload);

    if !config.api_key.trim().is_empty() {
        req = req.bearer_auth(config.api_key.trim());
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("请求大模型接口失败: {}", format_reqwest_error(&e)))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        let detail = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| extract_api_error(&v))
            .unwrap_or_else(|| body.chars().take(400).collect());
        return Err(format!("大模型返回异常状态 ({status}): {detail}"));
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    // Compatibility fallback: some OpenAI-compatible relays ignore stream=true and return plain JSON
    if content_type.contains("application/json") {
        let body = resp
            .text()
            .await
            .map_err(|e| format!("读取大模型响应失败: {}", format_reqwest_error(&e)))?;
        let v: serde_json::Value = serde_json::from_str(&body)
            .map_err(|e| format!("解析大模型 JSON 响应失败: {e}"))?;
        if let Some(api_err) = extract_api_error(&v) {
            return Err(format!("大模型接口返回错误: {api_err}"));
        }
        let full_content = extract_content_value(&v["choices"][0]["message"]["content"])
            .unwrap_or_default();
        if full_content.trim().is_empty() {
            return Err("大模型返回内容为空，请检查模型名称或接口配置".to_string());
        }
        emit(StreamChunkEvent::Delta {
            content: full_content.clone(),
        });
        let sql_guard = verify_sql_read_only(&full_content);
        emit(StreamChunkEvent::Done {
            full_content,
            sql_guard,
        });
        return Ok(());
    }

    let mut stream = resp.bytes_stream();
    let mut line_buffer = SseLineBuffer::new();
    let mut full_content = String::new();

    let mut handle_sse_line = |line: &str| -> Result<(), String> {
        let trimmed = line.trim();
        if !trimmed.starts_with("data:") {
            return Ok(());
        }
        let payload = trimmed.trim_start_matches("data:").trim();
        if payload == "[DONE]" || payload.is_empty() {
            return Ok(());
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(payload) {
            if let Some(api_err) = extract_api_error(&v) {
                return Err(format!("大模型流式响应返回错误: {api_err}"));
            }
            let delta_opt = extract_content_value(&v["choices"][0]["delta"]["content"])
                .or_else(|| extract_content_value(&v["choices"][0]["message"]["content"]));
            if let Some(delta) = delta_opt {
                if !delta.is_empty() {
                    full_content.push_str(&delta);
                    emit(StreamChunkEvent::Delta { content: delta });
                }
            }
        }
        Ok(())
    };

    while let Some(chunk_res) = stream.next().await {
        let bytes = chunk_res
            .map_err(|e| format!("读取流式响应失败: {}", format_reqwest_error(&e)))?;
        for line in line_buffer.push_chunk(&bytes) {
            handle_sse_line(&line)?;
        }
    }

    if let Some(line) = line_buffer.finish() {
        handle_sse_line(&line)?;
    }

    if full_content.trim().is_empty() {
        return Err("大模型未返回有效诊断内容，请点击设置中的「测试连通」检查接口配置".to_string());
    }

    let sql_guard = verify_sql_read_only(&full_content);
    emit(StreamChunkEvent::Done {
        full_content,
        sql_guard,
    });
    Ok(())
}

async fn emit_offline_markdown<F>(demo_markdown: &str, mut emit: F) -> Result<(), String>
where
    F: FnMut(StreamChunkEvent),
{
    let mut full_content = String::new();
    let chars: Vec<char> = demo_markdown.chars().collect();
    for chunk in chars.chunks(16) {
        let piece: String = chunk.iter().collect();
        full_content.push_str(&piece);
        emit(StreamChunkEvent::Delta { content: piece });
        tokio::time::sleep(Duration::from_millis(14)).await;
    }

    let sql_guard = verify_sql_read_only(&full_content);
    emit(StreamChunkEvent::Done {
        full_content,
        sql_guard,
    });
    Ok(())
}

pub async fn stream_diagnose<F>(
    config: &AppConfig,
    cluster: &ErrorCluster,
    ctx: &PreparedContext,
    emit: F,
) -> Result<(), String>
where
    F: FnMut(StreamChunkEvent),
{
    // If no API key is configured and not pointing to local Ollama, run built-in offline demo stream
    let is_local_ollama = is_local_endpoint(&config.api_base_url);
    if config.api_key.trim().is_empty() && !is_local_ollama {
        return run_offline_demo_stream(cluster, ctx, emit).await;
    }

    let (system_prompt, user_prompt) = build_prompt(cluster, ctx, &config.custom_prompt);
    let messages = vec![
        json!({ "role": "system", "content": system_prompt }),
        json!({ "role": "user", "content": user_prompt }),
    ];
    stream_chat_messages(config, messages, emit).await
}

pub const TRACE_ANALYSIS_SYSTEM_PROMPT: &str = r#"你是资深 Java 分布式系统与微服务链路排障专家。
请严格基于用户提供的同一 TraceId 下的【已脱敏完整请求时间线日志】（包含行号、时间戳、级别与关联堆栈），梳理该请求的完整执行过程并精准区分「第一推动力（源头故障）」与「次生级联报错」，严禁脱离日志内容编造不存在的类或数据。

请使用清晰的中文 Markdown，按以下 4 个章节输出：
## 1. 请求链路时间线还原
按时间顺序列出关键节点（引用 `[L行号]` 与时间点）：入口请求与关键入参 → 正常处理环节 → 首次异常/告警点 → 后续级联报错与请求结束状态。

## 2. 因果链条与根因定位（源头 vs 表象）
- **第一推动力（真正根因）**：明确指出最先出错的环节、行号及直接原因。
- **次生级联影响**：说明后续哪些报错/回滚是由源头问题触发的，避免排查走弯路。

## 3. 只读核查 SQL（严格仅限 SELECT）
如日志中出现业务表、单据号、部门/机构等线索，给出 1-2 条只读核查 SQL（放入 ```sql 代码块，严禁出现任何写操作）；若日志中无表线索可注明核查要点。

## 4. 处置与防护建议
给出针对性的临时恢复动作与代码/超时/熔断/兜底优化建议。"#;

pub fn build_trace_analysis_prompt(summary: &TraceTimelineSummary) -> (String, String) {
    let first_err = summary
        .first_error_line
        .map(|ln| format!("第 {ln} 行"))
        .unwrap_or_else(|| "无显式 ERROR 标记".to_string());
    let truncated_note = if summary.truncated {
        "（链路较长，已按上限裁剪保留核心前序节点与堆栈）"
    } else {
        "（完整链路）"
    };
    let user_prompt = format!(
        "### TraceId 链路概览\n- TraceId：`{}`\n- 时间跨度：{} ~ {}\n- 命中日志事件：共 {} 条（ERROR {} 条，WARN {} 条）{}\n- 首次异常行号：{}\n- 本地脱敏：已脱敏 {} 处敏感信息\n\n### 已脱敏请求链路时间线\n```text\n{}\n```\n",
        summary.trace_id,
        summary.first_timestamp,
        summary.last_timestamp,
        summary.total_events,
        summary.error_events,
        summary.warn_events,
        truncated_note,
        first_err,
        summary.sanitized_hits,
        summary.timeline_preview
    );
    (TRACE_ANALYSIS_SYSTEM_PROMPT.to_string(), user_prompt)
}

pub const GLOBAL_TRIAGE_SYSTEM_PROMPT: &str = r#"你是资深 Java 线上稳定性架构师与故障应急指挥专家（Incident Commander）。
请严格基于用户提供的【单份大日志全量异常聚类统计清单】（包含异常类型、业务代码位置、出现频次/占比、首次与末次时间、脱敏报错摘要），进行全局故障研判与优先级排序，禁止凭空编造未出现在清单中的异常。

请使用清晰的中文 Markdown，按以下 4 个章节输出：
## 1. 故障总体态势评估
用 3-4 句话概括本次日志的整体风险等级、核心异常爆发时间窗、主要受影响的业务模块或依赖组件。

## 2. 排查优先级分级（P0 / P1 / P2 噪音）
使用 Markdown 表格或分级清单，明确标注各主要异常的优先级：
- **P0（立即阻断/核心根因）**：高频、影响核心主流程或明显为源头故障的异常；
- **P1（次生受影响/局部故障）**：由 P0 引发或影响局部功能的异常；
- **P2（低频/可延后观察噪音）**：偶发抖动或非核心告警。

## 3. 跨异常因果关联推断
结合各类异常的「首次出现时间」「出现频次」及「业务类名/调用链特征」，推断哪些异常之间存在因果传导关系（例如：下游超时 → Feign 异常 → 上游空指针/事务回滚），明确建议研发先从哪 1-2 类异常切入即可一并解决连锁问题。

## 4. 一键可发群《线上异常排查简报》
在下方使用 Markdown 引用块（每行以 `>` 开头）输出一段结构紧凑、可直接复制到钉钉/企微/飞书故障群或值班日报的标准化简报，包含：日志规模、Top 核心异常、初步因果判断、建议排查顺序与下一步动作。"#;

pub fn build_global_triage_prompt(scan: &LogScanResult) -> (String, String) {
    let total_events = scan.total_error_events.max(1);
    let max_items = 30usize;
    let listed = scan.clusters.len().min(max_items);
    let size_mb = scan.file_size_bytes as f64 / (1024.0 * 1024.0);

    let mut user_prompt = format!(
        "### 日志文件全局统计\n- 文件名：{}\n- 日志体积：{:.2} MB | 总行数：{} 行\n- 报错事件总数：{} 条 | 聚合异常种类：{} 类（下方展示高频 Top {} 类）\n\n### 高频异常聚类清单（已脱敏）\n",
        scan.file_name,
        size_mb,
        scan.total_lines,
        scan.total_error_events,
        scan.clusters.len(),
        listed
    );

    for (idx, cluster) in scan.clusters.iter().take(max_items).enumerate() {
        let ratio = (cluster.count as f64 / total_events as f64) * 100.0;
        let loc = cluster
            .business_frame
            .as_ref()
            .map(|f| {
                format!(
                    "{}.{}:{}",
                    f.file_name,
                    f.method_name,
                    f.line_number.map(|n| n.to_string()).unwrap_or_else(|| "?".to_string())
                )
            })
            .unwrap_or_else(|| "未命中业务包帧".to_string());
        let raw_msg = if cluster.message.trim().is_empty() {
            cluster.fingerprint.as_str()
        } else {
            cluster.message.as_str()
        };
        let sanitized_msg = sanitizer::sanitize_text(raw_msg).sanitized_text;
        let clipped_msg: String = sanitized_msg.chars().take(180).collect();

        user_prompt.push_str(&format!(
            "{}. **{}** | 出现 **{} 次** ({:.1}%) | 位置：`{}` | 时间：`{} ~ {}` | TraceId样本：`{}`\n   - 摘要：{}\n",
            idx + 1,
            cluster.exception_type,
            cluster.count,
            ratio,
            loc,
            cluster.first_seen,
            cluster.last_seen,
            cluster.sample_trace_id.as_deref().unwrap_or("无"),
            clipped_msg
        ));
    }

    (GLOBAL_TRIAGE_SYSTEM_PROMPT.to_string(), user_prompt)
}

pub async fn stream_global_triage<F>(
    config: &AppConfig,
    scan: &LogScanResult,
    emit: F,
) -> Result<(), String>
where
    F: FnMut(StreamChunkEvent),
{
    if scan.clusters.is_empty() {
        return Err("当前日志未识别到异常聚类，无需进行全局研判".to_string());
    }

    let is_local_ollama = is_local_endpoint(&config.api_base_url);
    if config.api_key.trim().is_empty() && !is_local_ollama {
        return run_offline_global_triage_demo_stream(scan, emit).await;
    }

    let (system_prompt, user_prompt) = build_global_triage_prompt(scan);
    let messages = vec![
        json!({ "role": "system", "content": system_prompt }),
        json!({ "role": "user", "content": user_prompt }),
    ];
    stream_chat_messages(config, messages, emit).await
}

async fn run_offline_global_triage_demo_stream<F>(
    scan: &LogScanResult,
    emit: F,
) -> Result<(), String>
where
    F: FnMut(StreamChunkEvent),
{
    let total_events = scan.total_error_events.max(1);
    let mut table_rows = String::new();
    for (idx, cluster) in scan.clusters.iter().take(8).enumerate() {
        let short_exc = cluster
            .exception_type
            .rsplit('.')
            .next()
            .unwrap_or(&cluster.exception_type);
        let ratio = (cluster.count as f64 / total_events as f64) * 100.0;
        let priority = if idx < 2 || ratio >= 15.0 {
            "**P0（优先）**"
        } else if idx < 5 || ratio >= 5.0 {
            "P1（跟进）"
        } else {
            "P2（观察）"
        };
        let loc = cluster
            .business_frame
            .as_ref()
            .map(|f| format!("{}:{}", f.file_name, f.line_number.unwrap_or(0)))
            .unwrap_or_else(|| "-".to_string());
        table_rows.push_str(&format!(
            "| {priority} | `{short_exc}` | `{loc}` | {} ({:.1}%) | {} ~ {} |\n",
            cluster.count, ratio, cluster.first_seen, cluster.last_seen
        ));
    }

    let top1 = scan
        .clusters
        .first()
        .map(|c| {
            format!(
                "`{}`（{} 次）",
                c.exception_type.rsplit('.').next().unwrap_or(&c.exception_type),
                c.count
            )
        })
        .unwrap_or_else(|| "无".to_string());
    let top2 = scan
        .clusters
        .get(1)
        .map(|c| {
            format!(
                "`{}`（{} 次）",
                c.exception_type.rsplit('.').next().unwrap_or(&c.exception_type),
                c.count
            )
        })
        .unwrap_or_else(|| "无".to_string());
    let top3 = scan
        .clusters
        .get(2)
        .map(|c| {
            format!(
                "`{}`（{} 次）",
                c.exception_type.rsplit('.').next().unwrap_or(&c.exception_type),
                c.count
            )
        })
        .unwrap_or_else(|| "无".to_string());

    let size_mb = scan.file_size_bytes as f64 / (1024.0 * 1024.0);
    let demo_markdown = format!(
        r#"> 💡 **当前为离线演示模式**（未配置 API Key 时自动启用；在右上角「设置」接入真实大模型后，将结合全部异常语义深度推演因果关系）。

## 1. 故障总体态势评估
本次扫描 `{}`（{:.2} MB，共 {} 行），累计识别 **{} 条报错事件**，聚合为 **{} 类异常**。异常高度集中在头部几类高频故障（Top 1 为 {}），建议采用“先抓 P0 源头、再收敛级联报错”的排查策略，避免在几十类次生异常中分散精力。

## 2. 排查优先级分级（P0 / P1 / P2 噪音）

| 优先级 | 异常类型 | 业务位置 | 频次（占比） | 时间范围 |
| --- | --- | --- | --- | --- |
{table_rows}
## 3. 跨异常因果关联推断
1. **源头异常特征**：高频超时/连接异常（如 `SocketTimeoutException`）或数据库唯一约束/空值异常往往是第一推动力，发生后会直接导致调用方拿不到预期返回。
2. **级联传导路径**：当下游 RPC/数据库率先失败时，上游常在毫秒内紧跟抛出 `FeignInvokeException` 或 `NullPointerException`。建议先点击上方 **P0 异常胶囊** 切入单类诊断，并利用「TraceId 链路因果分析」确认同请求内最先出错的行号。

## 4. 一键可发群《线上异常排查简报》
> 【LogPilot 线上日志全局研判简报】
> - 排查日志：`{}`（{:.2} MB / {} 行），共扫描出 {} 条报错、聚合 {} 类异常。
> - 核心聚焦 Top 3：1) {}；2) {}；3) {}。
> - 初步研判：报错主要集中在上述 P0 头部异常，其余中低频异常疑似为其触发的次生级联报错。
> - 下一步动作：优先针对 P0 异常核对关联表基础配置与下游接口耗时，使用只读核查 SQL 确认受影响单据范围并同步现场处理。"#,
        scan.file_name,
        size_mb,
        scan.total_lines,
        scan.total_error_events,
        scan.clusters.len(),
        top1,
        scan.file_name,
        size_mb,
        scan.total_lines,
        scan.total_error_events,
        scan.clusters.len(),
        top1,
        top2,
        top3
    );

    emit_offline_markdown(&demo_markdown, emit).await
}

pub async fn stream_trace_analysis<F>(
    config: &AppConfig,
    summary: &TraceTimelineSummary,
    emit: F,
) -> Result<(), String>
where
    F: FnMut(StreamChunkEvent),
{
    let is_local_ollama = is_local_endpoint(&config.api_base_url);
    if config.api_key.trim().is_empty() && !is_local_ollama {
        return run_offline_trace_demo_stream(summary, emit).await;
    }

    let (system_prompt, user_prompt) = build_trace_analysis_prompt(summary);
    let messages = vec![
        json!({ "role": "system", "content": system_prompt }),
        json!({ "role": "user", "content": user_prompt }),
    ];
    stream_chat_messages(config, messages, emit).await
}

async fn run_offline_trace_demo_stream<F>(
    summary: &TraceTimelineSummary,
    emit: F,
) -> Result<(), String>
where
    F: FnMut(StreamChunkEvent),
{
    let first_err = summary
        .first_error_line
        .map(|ln| format!("`L{ln}`"))
        .unwrap_or_else(|| "链路末段".to_string());
    let key_lines: Vec<String> = summary
        .timeline_preview
        .lines()
        .filter(|l| l.starts_with("[L"))
        .take(5)
        .map(|l| {
            let clipped: String = l.chars().take(120).collect();
            format!("- `{clipped}`")
        })
        .collect();
    let timeline_bullets = if key_lines.is_empty() {
        "- （未提取到带行号的日志事件）".to_string()
    } else {
        key_lines.join("\n")
    };

    let demo_markdown = format!(
        r#"> 💡 **当前为离线演示模式**（未配置 API Key 时自动启用；在右上角「设置」接入真实大模型即可对任意 TraceId 开展深度因果推理）。

## 1. 请求链路时间线还原
本条请求 `TraceId: {}` 跨越 **{} ~ {}**，共捕获 **{} 条**链路事件（含 **{} 条 ERROR**、**{} 条 WARN**），关键日志轨迹如下：
{}

## 2. 因果链条与根因定位（源头 vs 表象）
- **第一推动力（源头故障）**：首次异常出现在 {}，通常由下游依赖超时、数据库约束冲突或核心配置缺失触发，导致后续流程拿到空对象或失败状态。
- **次生级联影响**：在源头报错之后若出现 `FeignInvokeException`、事务回滚或外层 `NullPointerException`，均属于源头异常向上传播后的次生表现，排查应优先盯紧 {} 及其前序 10~20 行的入参日志。

## 3. 只读核查 SQL（严格仅限 SELECT）
```sql
-- 按当前请求线索抽样核查关联单据状态与更新时间
SELECT id, bill_no, status, updated_at
FROM t_reimburse_bill
WHERE bill_no = ':bill_no'
ORDER BY updated_at DESC
LIMIT 20;
```

## 4. 处置与防护建议
1. **立即核对**：点击右上角「定位首次报错」直达 {}，核对前序业务入参与下游响应体。
2. **链路加固**：为外部调用配置合理超时与降级兜底，对关键返回值显式判空并输出清晰业务错误码，避免级联堆栈掩盖真正根因。"#,
        summary.trace_id,
        summary.first_timestamp,
        summary.last_timestamp,
        summary.total_events,
        summary.error_events,
        summary.warn_events,
        timeline_bullets,
        first_err,
        first_err,
        first_err
    );

    emit_offline_markdown(&demo_markdown, emit).await
}

pub async fn stream_diagnosis_followup<F>(
    config: &AppConfig,
    cluster: &ErrorCluster,
    ctx: &PreparedContext,
    history: &[ChatMessage],
    question: &str,
    emit: F,
) -> Result<(), String>
where
    F: FnMut(StreamChunkEvent),
{
    let trimmed_q = question.trim();
    if trimmed_q.is_empty() {
        return Err("追问内容不能为空".to_string());
    }

    let is_local_ollama = is_local_endpoint(&config.api_base_url);
    if config.api_key.trim().is_empty() && !is_local_ollama {
        return run_offline_followup_demo_stream(cluster, ctx, trimmed_q, emit).await;
    }

    let messages =
        build_followup_messages(cluster, ctx, &config.custom_prompt, history, trimmed_q);
    stream_chat_messages(config, messages, emit).await
}

async fn run_offline_followup_demo_stream<F>(
    cluster: &ErrorCluster,
    ctx: &PreparedContext,
    question: &str,
    emit: F,
) -> Result<(), String>
where
    F: FnMut(StreamChunkEvent),
{
    let lower = question.to_ascii_lowercase();
    let target_class = cluster
        .business_frame
        .as_ref()
        .map(|f| f.file_name.as_str())
        .unwrap_or("ExpenseAuditService.java");
    let target_method = cluster
        .business_frame
        .as_ref()
        .map(|f| f.method_name.as_str())
        .unwrap_or("checkBudget");
    let target_line = cluster
        .business_frame
        .as_ref()
        .and_then(|f| f.line_number)
        .unwrap_or(42);
    let table_name = ctx
        .ddl_matches
        .first()
        .map(|d| d.table_name.as_str())
        .unwrap_or("t_expense_budget");

    let demo_markdown = if lower.contains("diff")
        || question.contains("修复")
        || question.contains("补丁")
        || question.contains("代码")
    {
        format!(
            r#"> 💡 **离线演示模式 — 代码修复 Diff 建议**

### 最小侵入防御性修复补丁（`{target_class}` 第 {target_line} 行附近）

```diff
--- a/{target_class}
+++ b/{target_class}
@@ -{target_line},6 +{target_line},13 @@
 public void {target_method}(ExpenseBill bill) {{
-    BigDecimal budgetLimit = budgetRepo.findLimit(bill.getDeptCode(), bill.getFiscalYear());
-    if (bill.getAmount().compareTo(budgetLimit) > 0) {{
+    if (bill == null || bill.getAmount() == null) {{
+        throw new BizException("报销单据金额不能为空，请检查提交参数");
+    }}
+    BigDecimal budgetLimit = budgetRepo.findLimit(bill.getDeptCode(), bill.getFiscalYear());
+    if (budgetLimit == null) {{
+        log.warn("部门预算额度未配置, deptCode={{}}, fiscalYear={{}}", bill.getDeptCode(), bill.getFiscalYear());
+        throw new BizException("当前部门尚未配置年度预算额度，请联系财务管理员初始化后重试");
+    }}
+    if (bill.getAmount().compareTo(budgetLimit) > 0) {{
         throw new BizException("报销金额超出部门剩余预算额度");
     }}
 }}
```

### 回归检查要点
1. **异常类型转换**：将未捕获的系统级 `{}` 转为可预期业务异常，避免触发上游 Feign 重试与事务雪崩。
2. **日志降噪**：缺失配置记录 `WARN` 并附带业务主键，便于后续检索复核。"#,
            cluster.exception_type
        )
    } else if lower.contains("sql")
        || question.contains("查询")
        || question.contains("排查")
        || question.contains("表")
    {
        format!(
            r#"> 💡 **离线演示模式 — 深化只读核查 SQL**

### 1. 按部门与状态聚合排查异常数据分布
```sql
SELECT dept_code,
       status,
       COUNT(*) AS total_cnt,
       SUM(CASE WHEN budget_limit IS NULL THEN 1 ELSE 0 END) AS null_limit_cnt
FROM {table_name}
WHERE fiscal_year = 2026
GROUP BY dept_code, status
HAVING SUM(CASE WHEN budget_limit IS NULL THEN 1 ELSE 0 END) > 0
ORDER BY null_limit_cnt DESC
LIMIT 50;
```

### 2. 抽样查看最近更新的相关记录（兼容常规关系型数据库）
```sql
SELECT id, dept_code, fiscal_year, budget_limit, status, updated_at
FROM {table_name}
WHERE dept_code = ':dept_code'
ORDER BY updated_at DESC
LIMIT 20;
```

> 以上 SQL 均已通过只读安全护栏校验，可直接复制到只读从库核查。"#
        )
    } else if question.contains("话术")
        || question.contains("客户")
        || question.contains("回复")
        || question.contains("交付")
    {
        format!(
            r#"> 💡 **离线演示模式 — 多场景回复话术**

### 给客户 / 业务经办人（温和通俗版）
> 您好，刚刚我们已第一时间排查了您反馈的报错问题：目前定位到是该单据所属部门的年度预算基础配置尚未补全，系统在自动校验额度时触发了保护拦截。我们已同步给管理员核对并补齐配置，补齐后您重新提交单据即可正常通过，给您带来不便深表歉意。

### 给现场实施 / 交付群（高效协同版）
> 【定位同步】`{}`（日志出现 {} 次）已定位到 `{}` 第 {} 行，根因是 `{}` 表中对应部门缺少额度字段配置（`NULL`）。请现场先用核查 SQL 确认受影响部门并补齐基础数据，研发侧同步在下一补丁增加友好业务提示。

### 给研发评审群（技术简明版）
> `{}` `{}` L{} 未对 `budgetLimit` 判空导致 `{}`，建议补齐基础配置的同时增加空值防御校验与单测覆盖。"#,
            cluster.exception_type,
            cluster.count,
            target_class,
            target_line,
            table_name,
            target_class,
            target_method,
            target_line,
            cluster.exception_type
        )
    } else if question.contains("单测")
        || question.contains("测试")
        || lower.contains("junit")
        || lower.contains("test")
    {
        format!(
            r#"> 💡 **离线演示模式 — 边界单元测试骨架**

```java
@Test
void shouldThrowBizExceptionWhenBudgetLimitIsNull() {{
    ExpenseBill bill = new ExpenseBill();
    bill.setDeptCode("DEPT_001");
    bill.setFiscalYear(2026);
    bill.setAmount(new BigDecimal("1200.00"));

    when(budgetRepo.findLimit("DEPT_001", 2026)).thenReturn(null);

    BizException ex = assertThrows(BizException.class, () -> service.{target_method}(bill));
    assertTrue(ex.getMessage().contains("尚未配置"));
}}
```

建议再补充 2 条边界用例：`bill.getAmount() == null` 与 `amount.compareTo(budgetLimit) == 0`（刚好压线通过）。"#
        )
    } else {
        format!(
            r#"> 💡 **离线演示模式 — 追问解答**

针对你的追问 **「{question}」**，结合当前 `{}`（位于 `{target_class}` 第 {target_line} 行，共出现 {} 次）：

1. **优先核实方向**：建议点击顶部 `出现 {} 次` 或 `TraceId` 按钮跳至「日志关键字检索」，查看报错前 30 行的入参 JSON 与 SQL 绑定参数，确认触发空值/约束的具体业务单号。
2. **关联表核查**：重点核对 `{table_name}` 中是否存在未初始化或状态失效记录。
3. **接入真实大模型**：在右上角「设置」中填入 DeepSeek / OpenAI / 本地 Ollama 接口后，即可基于完整源码与 DDL 开展深度自由多轮对话。"#,
            cluster.exception_type, cluster.count, cluster.count
        )
    };

    emit_offline_markdown(&demo_markdown, emit).await
}

async fn run_offline_demo_stream<F>(
    cluster: &ErrorCluster,
    ctx: &PreparedContext,
    emit: F,
) -> Result<(), String>
where
    F: FnMut(StreamChunkEvent),
{
    let target_loc = cluster
        .business_frame
        .as_ref()
        .map(|f| format!("{}.{} (第 {} 行)", f.class_name, f.method_name, f.line_number.unwrap_or(0)))
        .unwrap_or_else(|| cluster.fingerprint.clone());

    let table_name = ctx
        .ddl_matches
        .first()
        .map(|d| d.table_name.as_str())
        .unwrap_or("t_expense_budget");

    let demo_markdown = format!(
        r#"> 💡 **当前为离线演示模式**（未配置 API Key 时自动启用；在右上角「设置」填入 DeepSeek / OpenAI / 本地 Ollama 地址即可切换真实大模型）。

## 1. 业务现象与报错解读（通俗版）
系统在执行业务校验环节时触发了 `{}`（本次日志共聚合出现 **{} 次**）。定位到的核心业务代码位于 `{}`，属于典型的基础配置缺失或脏数据导致的空值/约束异常，直接阻塞了用户的单据提交操作。

## 2. Top 3 根因假设（按概率排序）
1. **高概率（75%）— 部门/年度基础配置未初始化**：在 `{}` 处读取关联表 `{}` 的额度或配置字段时返回 `null`，代码未做空值兜底直接调用方法导致异常。
2. **中概率（18%）— 上游单据参数缺失或状态异常**：前端或外部接口传入的关键业务编码为空，导致查询条件未命中有效记录。
3. **低概率（7%）— 缓存与数据库不一致**：Redis/本地缓存中存在过期的空对象或历史脏数据，刷新不及时。

## 3. 只读核查 SQL（严格仅限 SELECT）
```sql
-- 核查触发报错的业务记录及关联配置是否缺失
SELECT id, dept_code, fiscal_year, budget_limit, status, updated_at
FROM {table_name}
WHERE dept_code = ':dept_code'
  AND fiscal_year = 2026
ORDER BY updated_at DESC
LIMIT 20;
```

```sql
-- 批量排查存在空值隐患的脏数据范围
SELECT dept_code, COUNT(*) AS missing_cnt
FROM {table_name}
WHERE budget_limit IS NULL
GROUP BY dept_code
LIMIT 50;
```

## 4. 修复建议与现场回复话术
- **代码/配置修复建议**：
  1. 在 `{}` 处增加 `Objects.isNull(...)` 防御性校验，缺失配置时抛出可读的业务异常（如 `"当前部门尚未配置2026年度预算额度，请联系财务管理员"`），避免直接抛出系统级堆栈。
  2. 为 `{table_name}` 补齐缺失部门的年度初始化数据。
- **给现场交付/用户的回复话术**：
  > 您好，已根据日志快速定位到问题原因：当前单据所属部门在系统中的年度额度/基础配置尚未初始化（或存在空值记录），导致提交校验未通过。请先使用上方只读 SQL 核对对应部门配置，补齐配置后重新提交即可；我们也会在下一版本中补充更友好的前端提示。
"#,
        cluster.exception_type, cluster.count, target_loc, target_loc, table_name, target_loc
    );

    emit_offline_markdown(&demo_markdown, emit).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_guard_allows_select_and_blocks_write_ops() {
        let md = r#"
```sql
-- safe query
SELECT id, amount FROM t_expense_bill WHERE id = 1;
```
```sql
DELETE FROM t_expense_bill WHERE id = 1;
```
"#;
        let report = verify_sql_read_only(md);
        assert_eq!(report.total_sql_blocks, 2);
        assert!(!report.all_read_only);
        assert_eq!(report.safe_sqls.len(), 1);
        assert_eq!(report.blocked_statements.len(), 1);
    }

    #[test]
    fn resolves_openai_compatible_endpoints() {
        assert_eq!(
            resolve_chat_completions_endpoint("https://api.maolaoapi.cc").unwrap(),
            "https://api.maolaoapi.cc/v1/chat/completions"
        );
        assert_eq!(
            resolve_chat_completions_endpoint("https://api.maolaoapi.cc/v1/").unwrap(),
            "https://api.maolaoapi.cc/v1/chat/completions"
        );
        assert_eq!(
            resolve_chat_completions_endpoint(" https://api.maolaoapi.cc/v1/chat/completions ")
                .unwrap(),
            "https://api.maolaoapi.cc/v1/chat/completions"
        );
        assert_eq!(
            resolve_chat_completions_endpoint("https://dashscope.aliyuncs.com/compatible-mode/v1")
                .unwrap(),
            "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions"
        );
        assert!(resolve_chat_completions_endpoint("api.maolaoapi.cc/v1").is_err());
    }

    #[test]
    fn omits_temperature_for_gpt5_and_reasoning_models() {
        assert!(!supports_custom_temperature("gpt-5.4-mini"));
        assert!(!supports_custom_temperature("openai/gpt-5"));
        assert!(!supports_custom_temperature("o3-mini"));
        assert!(supports_custom_temperature("gpt-4o-mini"));
        assert!(supports_custom_temperature("deepseek-chat"));
    }

    #[test]
    fn sse_line_buffer_preserves_multibyte_utf8_across_chunk_boundaries() {
        let raw = "data: {\"choices\":[{\"delta\":{\"content\":\"结果解读：排查空值 💡\"}}]}\r\ndata: [DONE]\n";
        let bytes = raw.as_bytes();

        // Feed byte-by-byte to split every single multi-byte UTF-8 sequence across chunks
        let mut buf = SseLineBuffer::new();
        let mut lines = Vec::new();
        for b in bytes.chunks(1) {
            lines.extend(buf.push_chunk(b));
        }
        if let Some(last) = buf.finish() {
            lines.push(last);
        }

        assert_eq!(lines.len(), 2);
        assert!(!lines[0].contains('\u{FFFD}'));
        assert_eq!(
            lines[0],
            "data: {\"choices\":[{\"delta\":{\"content\":\"结果解读：排查空值 💡\"}}]}"
        );
        assert_eq!(lines[1], "data: [DONE]");

        // Also verify decoding when split at 2-byte chunks without trailing newline
        let no_nl = "data: {\"choices\":[{\"delta\":{\"content\":\"结果解读\"}}]}";
        let mut buf2 = SseLineBuffer::new();
        let mut lines2 = Vec::new();
        for chunk in no_nl.as_bytes().chunks(2) {
            lines2.extend(buf2.push_chunk(chunk));
        }
        if let Some(last) = buf2.finish() {
            lines2.push(last);
        }
        assert_eq!(lines2, vec![no_nl.to_string()]);
    }

    #[test]
    fn resolves_models_endpoint_variants() {
        assert_eq!(
            resolve_models_endpoint("https://api.maolaoapi.cc").unwrap(),
            "https://api.maolaoapi.cc/v1/models"
        );
        assert_eq!(
            resolve_models_endpoint("https://api.maolaoapi.cc/v1/").unwrap(),
            "https://api.maolaoapi.cc/v1/models"
        );
        assert_eq!(
            resolve_models_endpoint("https://api.maolaoapi.cc/v1/chat/completions").unwrap(),
            "https://api.maolaoapi.cc/v1/models"
        );
        assert_eq!(
            resolve_models_endpoint("https://dashscope.aliyuncs.com/compatible-mode/v1").unwrap(),
            "https://dashscope.aliyuncs.com/compatible-mode/v1/models"
        );
        assert_eq!(
            resolve_models_endpoint("http://localhost:11434/v1").unwrap(),
            "http://localhost:11434/v1/models"
        );
    }

    #[test]
    fn parses_openai_and_ollama_model_lists() {
        let openai = json!({
            "object": "list",
            "data": [
                { "id": "gpt-6.1-terra" },
                { "id": "deepseek-chat" },
                { "id": "gpt-6.1-terra" },
                { "id": " " }
            ]
        });
        assert_eq!(
            parse_model_ids(&openai),
            vec!["deepseek-chat".to_string(), "gpt-6.1-terra".to_string()]
        );

        let ollama = json!({
            "models": [
                { "name": "qwen2.5-coder:14b" },
                { "name": "deepseek-r1:14b" }
            ]
        });
        assert_eq!(
            parse_model_ids(&ollama),
            vec!["deepseek-r1:14b".to_string(), "qwen2.5-coder:14b".to_string()]
        );
    }

    #[test]
    fn build_prompt_uses_custom_prompt_when_provided() {
        let cluster = ErrorCluster {
            id: "c1".to_string(),
            fingerprint: "fp1".to_string(),
            exception_type: "java.lang.NullPointerException".to_string(),
            message: "budgetLimit is null".to_string(),
            count: 3,
            first_seen: "2026-12-04 10:00:00".to_string(),
            last_seen: "2026-12-04 10:05:00".to_string(),
            sample_trace_id: Some("TR001".to_string()),
            business_frame: None,
            frames: vec![],
            raw_sample: "java.lang.NullPointerException".to_string(),
            occurrence_lines: vec![1, 5, 10],
        };
        let ctx = PreparedContext {
            sanitized: crate::models::SanitizeResult {
                sanitized_text: "java.lang.NullPointerException".to_string(),
                total_hits: 0,
                hits: vec![],
            },
            code_snippets: vec![],
            ddl_matches: vec![],
            related_cases: vec![],
            matched_projects: vec![],
        };

        let (default_sys, user_msg) = build_prompt(&cluster, &ctx, "   ");
        assert_eq!(default_sys, DEFAULT_SYSTEM_PROMPT);
        assert!(user_msg.contains("java.lang.NullPointerException"));

        let (custom_sys, _) = build_prompt(&cluster, &ctx, "  请仅输出根因和 PostgreSQL 查询语句  ");
        assert_eq!(custom_sys, "请仅输出根因和 PostgreSQL 查询语句");

        let history = vec![
            ChatMessage {
                role: "assistant".to_string(),
                content: "首轮诊断报告内容".to_string(),
            },
            ChatMessage {
                role: "user".to_string(),
                content: "   ".to_string(),
            },
        ];
        let msgs = build_followup_messages(&cluster, &ctx, "", &history, "生成修复 diff");
        assert_eq!(msgs.len(), 4);
        assert_eq!(msgs[0]["role"], "system");
        assert_eq!(msgs[1]["role"], "user");
        assert_eq!(msgs[2]["role"], "assistant");
        assert_eq!(msgs[2]["content"], "首轮诊断报告内容");
        assert_eq!(msgs[3]["role"], "user");
        assert_eq!(msgs[3]["content"], "生成修复 diff");

        let trace_summary = TraceTimelineSummary {
            trace_id: "req-112233".to_string(),
            total_events: 4,
            error_events: 2,
            warn_events: 1,
            first_timestamp: "2026-12-05 10:00:01".to_string(),
            last_timestamp: "2026-12-05 10:00:02".to_string(),
            first_error_line: Some(42),
            sanitized_hits: 1,
            truncated: false,
            timeline_preview: "[L42] ERROR SocketTimeoutException".to_string(),
        };
        let (trace_sys, trace_user) = build_trace_analysis_prompt(&trace_summary);
        assert!(trace_sys.contains("第一推动力"));
        assert!(trace_user.contains("req-112233"));
        assert!(trace_user.contains("第 42 行"));

        let mut cluster_with_phone = cluster.clone();
        cluster_with_phone.message = "用户手机号 13812345678 预算为空".to_string();
        let scan = LogScanResult {
            file_name: "prod.log".to_string(),
            file_size_bytes: 10 * 1024 * 1024,
            total_lines: 50_000,
            elapsed_ms: 420,
            total_error_events: 10,
            clusters: vec![cluster_with_phone],
        };
        let (triage_sys, triage_user) = build_global_triage_prompt(&scan);
        assert!(triage_sys.contains("排查优先级分级"));
        assert!(triage_user.contains("prod.log"));
        assert!(triage_user.contains("30.0%"));
        assert!(!triage_user.contains("13812345678"));
    }

    #[test]
    fn legacy_config_deserializes_with_default_theme_and_custom_prompt() {
        let legacy_json = r#"{
            "projectPath": "/tmp/demo",
            "ddlPath": "/tmp/schema.sql",
            "packagePrefix": "com.example",
            "apiBaseUrl": "https://api.deepseek.com/v1",
            "apiKey": "sk-test",
            "modelName": "deepseek-chat",
            "maxClusters": 50
        }"#;
        let cfg: AppConfig = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(cfg.theme, "dark");
        assert_eq!(cfg.custom_prompt, "");
    }

    #[test]
    fn legacy_diagnosis_case_deserializes_with_new_optional_fields() {
        let legacy_case = r#"{
            "id": "case_1",
            "createdAt": "2026/12/4 15:17:21",
            "exceptionType": "java.sql.SQLException",
            "fingerprint": "SQLException@RuleExecLogRepository",
            "summary": "value too large for column",
            "rootCause": "字段长度超限",
            "verifySql": "SELECT * FROM all_tab_columns;",
            "replyTemplate": ""
        }"#;
        let parsed: crate::models::DiagnosisCase = serde_json::from_str(legacy_case).unwrap();
        assert_eq!(parsed.id, "case_1");
        assert_eq!(parsed.full_report, "");
        assert_eq!(parsed.sanitized_stack, "");
        assert_eq!(parsed.note, "");
    }
}
