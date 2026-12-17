use crate::models::{
    ErrorCluster, LogScanResult, SoftErrorAnalysisSummary, SoftErrorGroupSummary, StackFrame,
};
use crate::sanitizer;
use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::LazyLock;

const MAX_SUMMARY_GROUPS: usize = 25;
const MAX_CLUES_PER_GROUP: usize = 5;
const MAX_OCCURRENCE_LINES_PER_GROUP: usize = 200;

static LOGGER_BRACKET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([A-Za-z_][\w$.]*(?:\.java)?)(?::(\d+))?$").unwrap()
});

static STD_HEADER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?P<ts>\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:[.,]\d{1,9})?)\s+(?P<level>ERROR|FATAL|WARN|WARNING|INFO|DEBUG|TRACE)\s+(?:(?:\d+\s+---\s+)?(?:\[[^\]]*\]\s*)*)?(?P<rest>.*)$",
    )
    .unwrap()
});

static STD_LOGGER_SEP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:traceId|trace_id|X-Trace-Id|tid)\s*[:=]\s*\S+\s+)*(?P<logger>[A-Za-z_][\w$.]*(?:\.java)?(?::\d+)?)\s+(?:-|::|:)\s+(?P<body>.*)$")
        .unwrap()
});

static KV_CODE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b(?:err_?code|error_?code|ret_?code|resp_?code|res_?code|biz_?code|status_?code|code)\s*[:=]\s*["']?([A-Za-z0-9_.-]{1,48})["']?"#,
    )
    .unwrap()
});

static KV_MSG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b(?:err_?msg|error_?msg|error_?message|ret_?msg|resp_?msg|res_?msg|biz_?msg|msg|message|reason)\s*[:=]\s*(?:"([^"\r\n]{1,180})"|'([^'\r\n]{1,180})'|([^,;\r\n\}\]]{1,140}))"#,
    )
    .unwrap()
});

static BIZ_KEY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:\b(?:bill_?no|order_?no|apply_?no|biz_?no|voucher_?no|req_?no|doc_?no|contract_?no|payment_?no|serial_?no)\b|单据号|单号|订单号)["']?\s*[:=]\s*["']?([A-Za-z0-9_-]{4,48})["']?"#,
    )
    .unwrap()
});

static NORM_UUID_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b")
        .unwrap()
});

static NORM_TS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\d{4}-\d{2}-\d{2}(?:[T ]\d{2}:\d{2}:\d{2}(?:[.,]\d{1,9})?)?").unwrap()
});

static NORM_IP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?\b").unwrap()
});

static NORM_DYNAMIC_KV_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b(order_?no|bill_?no|apply_?no|biz_?no|voucher_?no|req_?no|doc_?no|trace_?id|tid|request_?id|user_?id|agency_?id|dept_?code|phone|user_?phone|id_?card|remote_?ip|client_?ip|host|cost|elapsed|amount|money|balance|key)\s*([:=])\s*(?:"[^"\r\n]{0,80}"|'[^'\r\n]{0,80}'|[^\s,;\}\]]{1,80})"#,
    )
    .unwrap()
});

static NORM_ALNUM_ID_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:[A-Za-z]{1,6}[-_]?\d{5,}[A-Za-z0-9_-]*|[0-9a-fA-F]{12,})\b").unwrap()
});

static NORM_NUM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d+(?:\.\d+)?\b").unwrap());

#[derive(Debug, Clone, Default)]
pub struct StructuredLogHeader {
    #[allow(dead_code)]
    pub timestamp: Option<String>,
    pub log_level: String,
    pub class_name: Option<String>,
    pub file_name: Option<String>,
    pub line_number: Option<usize>,
    pub source_location: Option<String>,
    pub body: String,
}

#[derive(Debug, Clone, Default)]
pub struct SoftErrorInfo {
    pub biz_code: Option<String>,
    pub biz_msg: Option<String>,
    #[allow(dead_code)]
    pub biz_keys: Vec<String>,
}

fn classify_level_str(token: &str) -> Option<&'static str> {
    let t = token.trim();
    if t.len() == 1 {
        return match t.as_bytes()[0].to_ascii_uppercase() {
            b'E' | b'F' => Some("ERROR"),
            b'W' => Some("WARN"),
            b'I' => Some("INFO"),
            b'D' | b'T' => Some("DEBUG"),
            _ => None,
        };
    }
    if t.eq_ignore_ascii_case("ERROR") || t.eq_ignore_ascii_case("FATAL") {
        Some("ERROR")
    } else if t.eq_ignore_ascii_case("WARN") || t.eq_ignore_ascii_case("WARNING") {
        Some("WARN")
    } else if t.eq_ignore_ascii_case("INFO") {
        Some("INFO")
    } else if t.eq_ignore_ascii_case("DEBUG") || t.eq_ignore_ascii_case("TRACE") {
        Some("DEBUG")
    } else {
        None
    }
}

fn parse_logger_token(token: &str) -> Option<(String, String, Option<usize>, String)> {
    let trimmed = token.trim();
    if trimmed.is_empty() || trimmed.len() > 140 {
        return None;
    }
    let caps = LOGGER_BRACKET_RE.captures(trimmed)?;
    let raw_cls = caps.get(1)?.as_str();
    let line_num = caps.get(2).and_then(|m| m.as_str().parse::<usize>().ok());

    // Must look like a Java class/logger (starts with uppercase, or has package dots, or has `:line`).
    let has_upper_start = raw_cls
        .rsplit('.')
        .next()
        .and_then(|seg| seg.chars().next())
        .map(|c| c.is_ascii_uppercase())
        .unwrap_or(false);
    if !has_upper_start && !raw_cls.contains('.') && line_num.is_none() {
        return None;
    }
    // Reject obvious thread/service/level tokens
    let lower = raw_cls.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "error" | "fatal" | "warn" | "warning" | "info" | "debug" | "trace" | "main"
    ) {
        return None;
    }

    let clean_cls = raw_cls.trim_end_matches(".java");
    let short_cls = clean_cls
        .rsplit('.')
        .next()
        .unwrap_or(clean_cls)
        .split('$')
        .next()
        .unwrap_or(clean_cls);
    if short_cls.is_empty() {
        return None;
    }
    let file_name = format!("{short_cls}.java");
    let source_location = match line_num {
        Some(ln) => format!("{short_cls}:{ln}"),
        None => short_cls.to_string(),
    };
    Some((clean_cls.to_string(), file_name, line_num, source_location))
}

fn is_timestamp_like(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 19
        && b[0..4].iter().all(|c| c.is_ascii_digit())
        && b[4] == b'-'
        && b[5..7].iter().all(|c| c.is_ascii_digit())
        && b[7] == b'-'
        && b[8..10].iter().all(|c| c.is_ascii_digit())
        && (b[10] == b' ' || b[10] == b'T')
        && b[11..13].iter().all(|c| c.is_ascii_digit())
        && b[13] == b':'
        && b[14..16].iter().all(|c| c.is_ascii_digit())
        && b[16] == b':'
        && b[17..19].iter().all(|c| c.is_ascii_digit())
}

/// Parses either bracketed production log headers:
/// `[2026-12-05 08:10:25.591] [svc] [thread] [TID: xxx] [E] [ExpenseHandler:174] message...`
/// or standard Logback/Spring Boot headers:
/// `2026-12-05 08:10:25.591 ERROR [thread] traceId=xxx com.pkg.ExpenseHandler - message...`
pub fn parse_structured_header(line: &str) -> StructuredLogHeader {
    let trimmed = line.trim_start();

    // Format A: Leading bracketed metadata groups
    if trimmed.starts_with('[') {
        let bytes = trimmed.as_bytes();
        let mut cursor = 0usize;
        let mut timestamp: Option<String> = None;
        let mut log_level = String::new();
        let mut class_name: Option<String> = None;
        let mut file_name: Option<String> = None;
        let mut line_number: Option<usize> = None;
        let mut source_location: Option<String> = None;
        let mut bracket_count = 0usize;
        let mut saw_level = false;

        while cursor < bytes.len() && bracket_count < 8 {
            while cursor < bytes.len() && (bytes[cursor] == b' ' || bytes[cursor] == b'\t') {
                cursor += 1;
            }
            if cursor >= bytes.len() || bytes[cursor] != b'[' {
                break;
            }
            let inner_start = cursor + 1;
            // Don't consume JSON array `[ { ... } ]` or overly long brackets
            if inner_start < bytes.len() && (bytes[inner_start] == b'{' || bytes[inner_start] == b'"')
            {
                break;
            }
            let Some(rel_end) = memchr::memchr(b']', &bytes[inner_start..]) else {
                break;
            };
            if rel_end > 160 {
                break;
            }
            let inner = &trimmed[inner_start..inner_start + rel_end];
            // If we already saw level + logger, stop consuming further brackets so business `[tag]` stays in body
            if saw_level && source_location.is_some() {
                break;
            }
            // If we already saw level and this next bracket is NOT a valid Java logger token, stop consuming
            if saw_level && parse_logger_token(inner).is_none() {
                break;
            }

            if bracket_count == 0 && is_timestamp_like(inner.trim()) {
                timestamp = Some(inner.trim().to_string());
            } else if !saw_level {
                if let Some(lvl) = classify_level_str(inner) {
                    log_level = lvl.to_string();
                    saw_level = true;
                }
            } else if let Some((cls, fname, ln, loc)) = parse_logger_token(inner) {
                class_name = Some(cls);
                file_name = Some(fname);
                line_number = ln;
                source_location = Some(loc);
            }

            cursor = inner_start + rel_end + 1;
            bracket_count += 1;
        }

        if bracket_count > 0 && (timestamp.is_some() || !log_level.is_empty()) {
            let mut body = trimmed[cursor..].trim_start();
            if let Some(stripped) = body.strip_prefix("- ") {
                body = stripped.trim_start();
            } else if let Some(stripped) = body.strip_prefix(": ") {
                body = stripped.trim_start();
            }
            return StructuredLogHeader {
                timestamp,
                log_level,
                class_name,
                file_name,
                line_number,
                source_location,
                body: body.trim().to_string(),
            };
        }
    }

    // Format B: Standard Spring Boot / Logback header
    if let Some(caps) = STD_HEADER_RE.captures(trimmed) {
        let timestamp = caps.name("ts").map(|m| m.as_str().to_string());
        let raw_level = caps.name("level").map(|m| m.as_str()).unwrap_or("");
        let log_level = classify_level_str(raw_level)
            .unwrap_or(raw_level)
            .to_string();
        let rest = caps.name("rest").map(|m| m.as_str()).unwrap_or("").trim();

        if let Some(l_caps) = STD_LOGGER_SEP_RE.captures(rest) {
            let logger = l_caps.name("logger").map(|m| m.as_str()).unwrap_or("");
            let body = l_caps.name("body").map(|m| m.as_str()).unwrap_or("").trim();
            if let Some((cls, fname, ln, loc)) = parse_logger_token(logger) {
                return StructuredLogHeader {
                    timestamp,
                    log_level,
                    class_name: Some(cls),
                    file_name: Some(fname),
                    line_number: ln,
                    source_location: Some(loc),
                    body: body.to_string(),
                };
            }
            return StructuredLogHeader {
                timestamp,
                log_level,
                class_name: None,
                file_name: None,
                line_number: None,
                source_location: None,
                body: body.to_string(),
            };
        }

        return StructuredLogHeader {
            timestamp,
            log_level,
            class_name: None,
            file_name: None,
            line_number: None,
            source_location: None,
            body: rest.to_string(),
        };
    }

    StructuredLogHeader {
        timestamp: None,
        log_level: String::new(),
        class_name: None,
        file_name: None,
        line_number: None,
        source_location: None,
        body: trimmed.to_string(),
    }
}

fn is_framework_class(class_name: &str) -> bool {
    let lower = class_name.to_ascii_lowercase();
    lower.starts_with("org.springframework.")
        || lower.starts_with("org.apache.")
        || lower.starts_with("java.")
        || lower.starts_with("javax.")
        || lower.starts_with("jakarta.")
        || lower.starts_with("sun.")
        || lower.starts_with("com.zaxxer.")
        || lower.starts_with("io.netty.")
        || lower.starts_with("ch.qos.")
        || lower.starts_with("com.mysql.")
        || lower.starts_with("org.mybatis.")
}

/// Synthesizes a `StackFrame` from logger location (e.g. `[ExpenseHandler:174]`)
/// so `code_locator` can directly locate the Java file and line number even without a stack trace.
pub fn build_synthetic_frame(
    header: &StructuredLogHeader,
    package_prefix: &str,
) -> Option<StackFrame> {
    let class_name = header.class_name.as_ref()?;
    let file_name = header.file_name.as_ref()?;
    let is_business = if class_name.contains('.') {
        package_prefix
            .split(|c| c == ',' || c == ';' || c == '\n')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .any(|prefix| class_name.starts_with(prefix))
            || !is_framework_class(class_name)
    } else {
        true
    };

    Some(StackFrame {
        class_name: class_name.clone(),
        method_name: String::new(),
        file_name: file_name.clone(),
        line_number: header.line_number,
        raw_line: header
            .source_location
            .as_ref()
            .map(|loc| format!("[{loc}]"))
            .unwrap_or_else(|| class_name.clone()),
        is_business,
    })
}

pub fn is_success_code(code: &str) -> bool {
    let norm = code.trim().to_ascii_lowercase();
    matches!(
        norm.as_str(),
        "" | "0"
            | "00"
            | "000"
            | "0000"
            | "00000"
            | "000000"
            | "200"
            | "201"
            | "204"
            | "2000"
            | "20000"
            | "200000"
            | "ok"
            | "success"
            | "succeeded"
            | "true"
            | "normal"
            | "pass"
    )
}

fn value_to_scalar_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn lookup_ci<'a>(map: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for wanted in keys {
        if let Some(v) = map.get(*wanted) {
            return Some(v);
        }
        for (k, v) in map {
            if k.eq_ignore_ascii_case(wanted) {
                return Some(v);
            }
        }
    }
    None
}

fn extract_from_json_object(obj: &serde_json::Map<String, Value>) -> Option<(Option<String>, Option<String>, bool)> {
    const CODE_KEYS: &[&str] = &[
        "errCode",
        "errorCode",
        "bizCode",
        "retCode",
        "respCode",
        "resCode",
        "error_code",
        "err_code",
        "statusCode",
        "code",
        "status",
    ];
    const MSG_KEYS: &[&str] = &[
        "errMsg",
        "errorMsg",
        "errorMessage",
        "bizMsg",
        "retMsg",
        "respMsg",
        "resMsg",
        "error_msg",
        "err_msg",
        "msg",
        "message",
        "reason",
        "detail",
    ];
    const SUCCESS_KEYS: &[&str] = &["success", "ok", "isSuccess"];

    let raw_code = lookup_ci(obj, CODE_KEYS).and_then(value_to_scalar_string);
    let raw_msg = lookup_ci(obj, MSG_KEYS)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let explicit_false = lookup_ci(obj, SUCCESS_KEYS)
        .and_then(|v| {
            v.as_bool().or_else(|| {
                v.as_str()
                    .map(|s| !s.trim().eq_ignore_ascii_case("false"))
            })
        })
        .map(|b| !b)
        .unwrap_or(false);

    if let Some(code) = raw_code {
        if !is_success_code(&code) {
            return Some((Some(code), raw_msg, true));
        }
        if explicit_false {
            return Some((Some("BIZ_FAIL".to_string()), raw_msg, true));
        }
        return Some((None, raw_msg, false));
    }

    if explicit_false {
        return Some((Some("BIZ_FAIL".to_string()), raw_msg, true));
    }

    // Check common 1-level nested envelopes
    for nested_key in ["result", "data", "body", "header", "response", "error", "meta"] {
        if let Some(Value::Object(child)) = lookup_ci(obj, &[nested_key]) {
            if let Some(found) = extract_from_json_object(child) {
                if found.2 {
                    return Some(found);
                }
            }
        }
    }

    None
}

/// Finds up to 3 balanced JSON objects inside `text` and parses them.
fn find_json_objects(text: &str) -> Vec<Value> {
    let bytes = text.as_bytes();
    let mut results = Vec::new();
    let mut i = 0usize;

    while i < bytes.len() && results.len() < 3 {
        let Some(rel_open) = memchr::memchr(b'{', &bytes[i..]) else {
            break;
        };
        let start = i + rel_open;
        let mut depth = 0usize;
        let mut in_string = false;
        let mut escaped = false;
        let mut end: Option<usize> = None;

        for (offset, &b) in bytes[start..].iter().enumerate() {
            if offset > 8192 {
                break;
            }
            if in_string {
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == b'"' {
                    in_string = false;
                }
                continue;
            }
            match b {
                b'"' => in_string = true,
                b'{' => depth += 1,
                b'}' => {
                    if depth > 0 {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(start + offset);
                            break;
                        }
                    }
                }
                _ => {}
            }
        }

        if let Some(end_idx) = end {
            if let Ok(val) = serde_json::from_str::<Value>(&text[start..=end_idx]) {
                if val.is_object() {
                    results.push(val);
                }
            }
            i = end_idx + 1;
        } else {
            i = start + 1;
        }
    }

    results
}

fn extract_biz_keys(text: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for caps in BIZ_KEY_RE.captures_iter(text) {
        if let Some(m) = caps.get(1) {
            let val = m.as_str().trim();
            if val.len() >= 4 && !keys.iter().any(|existing: &String| existing == val) {
                keys.push(val.to_string());
                if keys.len() >= 4 {
                    break;
                }
            }
        }
    }
    keys
}

/// Extracts business failure code, clean business message, and business key clues from a log body.
pub fn extract_soft_error_info(body: &str) -> SoftErrorInfo {
    let mut info = SoftErrorInfo {
        biz_keys: extract_biz_keys(body),
        ..Default::default()
    };

    if body.contains('{') {
        let objs = find_json_objects(body);
        if !objs.is_empty() {
            for val in &objs {
                if let Some(map) = val.as_object() {
                    if let Some((code_opt, msg_opt, is_fail)) = extract_from_json_object(map) {
                        if is_fail {
                            info.biz_code = code_opt;
                            info.biz_msg = msg_opt;
                            return info;
                        }
                    }
                }
            }
        }
    }

    // Fallback to Key=Value extraction (e.g. `code=SIGN_MISMATCH`, `errCode: BIZ_4001`)
    for caps in KV_CODE_RE.captures_iter(body) {
        if let Some(m) = caps.get(1) {
            let code = m.as_str().trim();
            if !is_success_code(code) {
                info.biz_code = Some(code.to_string());
                break;
            }
        }
    }

    if let Some(caps) = KV_MSG_RE.captures(body) {
        let msg = caps
            .get(1)
            .or_else(|| caps.get(2))
            .or_else(|| caps.get(3))
            .map(|m| m.as_str().trim())
            .unwrap_or("");
        if !msg.is_empty() {
            info.biz_msg = Some(msg.to_string());
        }
    }

    info
}

/// Normalizes dynamic tokens (timestamps, UUIDs, IPs, order/bill numbers, numbers)
/// so identical non-stack errors cluster cleanly instead of fragmenting into `×1` cards.
pub fn normalize_soft_message(msg: &str) -> String {
    let s1 = NORM_UUID_RE.replace_all(msg, "<UUID>");
    let s2 = NORM_TS_RE.replace_all(&s1, "<TIME>");
    let s3 = NORM_IP_RE.replace_all(&s2, "<IP>");
    let s4 = NORM_DYNAMIC_KV_RE.replace_all(&s3, "$1$2<VAL>");
    let s5 = NORM_ALNUM_ID_RE.replace_all(&s4, "<ID>");
    let s6 = NORM_NUM_RE.replace_all(&s5, "<NUM>");

    let collapsed = s6.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(72).collect()
}

pub fn is_soft_cluster(cluster: &ErrorCluster) -> bool {
    cluster.cluster_kind == "soft_biz_error"
        || cluster.cluster_kind == "app_error"
        || cluster.exception_type == "ApplicationErrorLog"
}

fn pick_earlier(a: &str, b: &str) -> String {
    if a.is_empty() || a == "未知时间" {
        return b.to_string();
    }
    if b.is_empty() || b == "未知时间" {
        return a.to_string();
    }
    if a <= b {
        a.to_string()
    } else {
        b.to_string()
    }
}

fn pick_later(a: &str, b: &str) -> String {
    if a.is_empty() || a == "未知时间" {
        return b.to_string();
    }
    if b.is_empty() || b == "未知时间" {
        return a.to_string();
    }
    if a >= b {
        a.to_string()
    } else {
        b.to_string()
    }
}

/// Builds a `SoftErrorAnalysisSummary` directly from already-clustered non-stack / soft errors.
pub fn build_summary_from_clusters(scan: &LogScanResult) -> SoftErrorAnalysisSummary {
    let soft_clusters: Vec<&ErrorCluster> =
        scan.clusters.iter().filter(|c| is_soft_cluster(c)).collect();

    let total_soft_errors: usize = soft_clusters.iter().map(|c| c.count).sum();
    let denom = total_soft_errors.max(1) as f64;

    let mut first_ts = String::new();
    let mut last_ts = String::new();
    let mut sanitized_hits = 0usize;
    let mut unique_codes: HashSet<String> = HashSet::new();
    let mut groups: Vec<SoftErrorGroupSummary> = Vec::new();

    for c in soft_clusters.iter().take(MAX_SUMMARY_GROUPS) {
        first_ts = pick_earlier(&first_ts, &c.first_seen);
        last_ts = pick_later(&last_ts, &c.last_seen);
        if let Some(code) = &c.biz_code {
            if !code.trim().is_empty() {
                unique_codes.insert(code.clone());
            }
        }

        let san = sanitizer::sanitize_text(&c.raw_sample);
        sanitized_hits += san.total_hits;
        let clipped_sample: String = san.sanitized_text.chars().take(420).collect();

        let sample_biz_keys: Vec<String> = extract_biz_keys(&c.raw_sample)
            .into_iter()
            .map(|k| sanitizer::sanitize_text(&k).sanitized_text)
            .take(MAX_CLUES_PER_GROUP)
            .collect();

        let display_msg = c
            .biz_msg
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&c.message);
        let san_msg = sanitizer::sanitize_text(display_msg).sanitized_text;

        groups.push(SoftErrorGroupSummary {
            key: c.fingerprint.clone(),
            biz_code: c.biz_code.clone(),
            biz_msg: san_msg.chars().take(180).collect(),
            source_location: c.source_location.clone().or_else(|| {
                c.business_frame
                    .as_ref()
                    .map(|f| format!("{}:{}", f.file_name, f.line_number.unwrap_or(0)))
            }),
            log_level: if c.log_level.is_empty() {
                "ERROR".to_string()
            } else {
                c.log_level.clone()
            },
            count: c.count,
            ratio: (c.count as f64 / denom) * 100.0,
            first_seen: c.first_seen.clone(),
            last_seen: c.last_seen.clone(),
            sample_trace_ids: c.sample_trace_id.clone().into_iter().collect(),
            sample_biz_keys,
            sanitized_samples: vec![clipped_sample],
            occurrence_lines: c
                .occurrence_lines
                .iter()
                .copied()
                .take(MAX_OCCURRENCE_LINES_PER_GROUP)
                .collect(),
            cluster_id: Some(c.id.clone()),
        });
    }

    SoftErrorAnalysisSummary {
        scope_label: format!("全量非堆栈软报错 · {}", scan.file_name),
        total_scanned_lines: scan.total_lines,
        total_soft_errors,
        unique_groups: soft_clusters.len(),
        unique_biz_codes: unique_codes.len(),
        first_timestamp: if first_ts.is_empty() {
            "未知".to_string()
        } else {
            first_ts
        },
        last_timestamp: if last_ts.is_empty() {
            "未知".to_string()
        } else {
            last_ts
        },
        sanitized_hits,
        truncated: soft_clusters.len() > MAX_SUMMARY_GROUPS,
        groups,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bracketed_error_header_and_extracts_location_and_kv_code() {
        let line = "[2026-12-05 08:10:25.591] [budget-sync-worker] [http-nio-8080-exec-19] [TID: req-7f562b62498c5c4e] [E] [ExpenseHandler:174] 第三方支付网关回调验签失败, orderNo=PAY2026120599182, remoteIp=192.168.10.55, code=SIGN_MISMATCH";
        let header = parse_structured_header(line);
        assert_eq!(header.timestamp.as_deref(), Some("2026-12-05 08:10:25.591"));
        assert_eq!(header.log_level, "ERROR");
        assert_eq!(header.source_location.as_deref(), Some("ExpenseHandler:174"));
        assert_eq!(header.file_name.as_deref(), Some("ExpenseHandler.java"));
        assert_eq!(header.line_number, Some(174));
        assert!(header.body.starts_with("第三方支付网关回调验签失败"));

        let info = extract_soft_error_info(&header.body);
        assert_eq!(info.biz_code.as_deref(), Some("SIGN_MISMATCH"));
        assert_eq!(info.biz_keys, vec!["PAY2026120599182"]);

        let frame = build_synthetic_frame(&header, "com.bosssoft").unwrap();
        assert_eq!(frame.file_name, "ExpenseHandler.java");
        assert_eq!(frame.line_number, Some(174));
        assert!(frame.is_business);
    }

    #[test]
    fn extracts_json_business_failure_and_ignores_success_codes() {
        let fail_body = r#"预算接口返回: {"code":"500","msg":"预算余额不足","data":{"billNo":"BX2026120500812"}}"#;
        let info = extract_soft_error_info(fail_body);
        assert_eq!(info.biz_code.as_deref(), Some("500"));
        assert_eq!(info.biz_msg.as_deref(), Some("预算余额不足"));
        assert_eq!(info.biz_keys, vec!["BX2026120500812"]);

        let ok_body = r#"预算接口返回: {"code":"200","msg":"success","success":true}"#;
        let ok_info = extract_soft_error_info(ok_body);
        assert!(ok_info.biz_code.is_none());

        let bool_fail = r#"调用返回: {"success":false,"message":"单据已锁定"}"#;
        let bf_info = extract_soft_error_info(bool_fail);
        assert_eq!(bf_info.biz_code.as_deref(), Some("BIZ_FAIL"));
        assert_eq!(bf_info.biz_msg.as_deref(), Some("单据已锁定"));
    }

    #[test]
    fn normalizes_dynamic_values_to_same_fingerprint() {
        let a = "第三方支付网关回调验签失败, orderNo=PAY2026120599182, remoteIp=192.168.10.55, code=SIGN_MISMATCH";
        let b = "第三方支付网关回调验签失败, orderNo=PAY2026120500001, remoteIp=10.10.1.99, code=SIGN_MISMATCH";
        assert_eq!(normalize_soft_message(a), normalize_soft_message(b));
    }
}
