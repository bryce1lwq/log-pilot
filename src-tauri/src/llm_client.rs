use crate::models::{
    AppConfig, ErrorCluster, LlmModelsResult, LlmTestResult, PreparedContext, SqlGuardReport,
    StreamChunkEvent,
};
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

pub async fn stream_diagnose<F>(
    config: &AppConfig,
    cluster: &ErrorCluster,
    ctx: &PreparedContext,
    mut emit: F,
) -> Result<(), String>
where
    F: FnMut(StreamChunkEvent),
{
    // If no API key is configured and not pointing to local Ollama, run built-in offline demo stream
    let is_local_ollama = is_local_endpoint(&config.api_base_url);
    if config.api_key.trim().is_empty() && !is_local_ollama {
        return run_offline_demo_stream(cluster, ctx, emit).await;
    }

    let endpoint = resolve_chat_completions_endpoint(&config.api_base_url)?;
    let model = config.model_name.trim();
    if model.is_empty() {
        return Err("Model Name 不能为空，请在「设置」中填写模型名称".to_string());
    }

    let (system_prompt, user_prompt) = build_prompt(cluster, ctx, &config.custom_prompt);
    let client = build_http_client(120)?;

    let mut payload = json!({
        "model": model,
        "stream": true,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ]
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

async fn run_offline_demo_stream<F>(
    cluster: &ErrorCluster,
    ctx: &PreparedContext,
    mut emit: F,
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

    let mut full_content = String::new();
    let chars: Vec<char> = demo_markdown.chars().collect();
    for chunk in chars.chunks(14) {
        let piece: String = chunk.iter().collect();
        full_content.push_str(&piece);
        emit(StreamChunkEvent::Delta { content: piece });
        tokio::time::sleep(Duration::from_millis(16)).await;
    }

    let sql_guard = verify_sql_read_only(&full_content);
    emit(StreamChunkEvent::Done {
        full_content,
        sql_guard,
    });
    Ok(())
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
