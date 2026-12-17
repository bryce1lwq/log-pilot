use crate::log_source;
use crate::models::{ErrorCluster, LogScanResult, ScanProgressEvent, StackFrame};
use crate::soft_error;
use aho_corasick::AhoCorasick;
use memchr::memmem;
use regex::Regex;
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Instant;

const READ_BUF_SIZE: usize = 512 * 1024;
const HEADER_LEVEL_SCAN_LIMIT: usize = 320;
const MAX_CLUSTER_OCCURRENCE_LINES: usize = 2000;

static EXCEPTION_HINT_AC: LazyLock<AhoCorasick> = LazyLock::new(|| {
    AhoCorasick::new(["Exception", "Error", "Throwable"]).unwrap()
});

static EXCEPTION_WORD_FINDER: LazyLock<memmem::Finder<'static>> =
    LazyLock::new(|| memmem::Finder::new(b"Exception"));

static STACK_FRAME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*at\s+([\w.$]+)\.([\w$<>]+)\(([^():]+)(?::(\d+))?\)").unwrap()
});

static EXCEPTION_HEADER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|Caused by:\s*)([a-zA-Z0-9_$.]*(?:Exception|Error|Throwable))(?::\s*(.*))?$")
        .unwrap()
});

static TRACE_ID_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:traceId|trace_id|X-Trace-Id|tid)\s*[:=]\s*([a-zA-Z0-9_-]{6,64})").unwrap()
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeaderLevel {
    Error,
    Warn,
    Info,
    Debug,
}

#[derive(Default)]
struct RawErrorEvent {
    start_line: usize,
    timestamp: String,
    trace_id: Option<String>,
    is_error_level: bool,
    lines: Vec<String>,
}

impl RawErrorEvent {
    fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

#[inline]
fn strip_line_ending_and_bom(mut slice: &[u8], is_first_line: bool) -> &[u8] {
    if let Some(s) = slice.strip_suffix(b"\n") {
        slice = s;
    }
    if let Some(s) = slice.strip_suffix(b"\r") {
        slice = s;
    }
    if is_first_line {
        if let Some(s) = slice.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
            slice = s;
        }
    }
    slice
}

#[inline]
fn trim_ascii_start(mut slice: &[u8]) -> &[u8] {
    while let Some(&b) = slice.first() {
        if b == b' ' || b == b'\t' {
            slice = &slice[1..];
        } else {
            break;
        }
    }
    slice
}

#[inline]
fn is_4_digits(b: &[u8]) -> bool {
    b.len() >= 4
        && b[0].is_ascii_digit()
        && b[1].is_ascii_digit()
        && b[2].is_ascii_digit()
        && b[3].is_ascii_digit()
}

#[inline]
fn is_2_digits(b: &[u8]) -> bool {
    b.len() >= 2 && b[0].is_ascii_digit() && b[1].is_ascii_digit()
}

#[inline]
fn classify_level_token(token: &[u8]) -> Option<HeaderLevel> {
    if token.len() == 1 {
        return match token[0].to_ascii_uppercase() {
            b'E' | b'F' => Some(HeaderLevel::Error),
            b'W' => Some(HeaderLevel::Warn),
            b'I' => Some(HeaderLevel::Info),
            b'D' | b'T' => Some(HeaderLevel::Debug),
            _ => None,
        };
    }
    if token.eq_ignore_ascii_case(b"ERROR") || token.eq_ignore_ascii_case(b"FATAL") {
        Some(HeaderLevel::Error)
    } else if token.eq_ignore_ascii_case(b"WARN") || token.eq_ignore_ascii_case(b"WARNING") {
        Some(HeaderLevel::Warn)
    } else if token.eq_ignore_ascii_case(b"INFO") {
        Some(HeaderLevel::Info)
    } else if token.eq_ignore_ascii_case(b"DEBUG") || token.eq_ignore_ascii_case(b"TRACE") {
        Some(HeaderLevel::Debug)
    } else {
        None
    }
}

/// Scans the leading header portion (up to `HEADER_LEVEL_SCAN_LIMIT` bytes, stopping before JSON `{`)
/// for either bare word levels (`ERROR`, `INFO`, ...) or bracketed levels (`[E]`, `[I]`, `[ERROR]`, ...).
fn detect_header_level(prefix: &[u8]) -> Option<HeaderLevel> {
    let limit = prefix.len().min(HEADER_LEVEL_SCAN_LIMIT);
    let scan = &prefix[..limit];
    let mut i = 0usize;

    while i < scan.len() {
        let b = scan[i];
        if b == b'{' {
            break;
        }
        if b == b'[' {
            let start = i + 1;
            if let Some(rel_end) = memchr::memchr(b']', &scan[start..]) {
                let inner = &scan[start..start + rel_end];
                let mut trimmed = trim_ascii_start(inner);
                while let Some(&last) = trimmed.last() {
                    if last == b' ' || last == b'\t' {
                        trimmed = &trimmed[..trimmed.len() - 1];
                    } else {
                        break;
                    }
                }
                if let Some(lvl) = classify_level_token(trimmed) {
                    return Some(lvl);
                }
                i = start + rel_end + 1;
                continue;
            }
            i += 1;
            continue;
        }

        if b.is_ascii_alphabetic() {
            let prev_is_sep = i == 0 || scan[i - 1] == b' ' || scan[i - 1] == b'\t';
            let mut end = i + 1;
            while end < scan.len() && scan[end].is_ascii_alphabetic() {
                end += 1;
            }
            if prev_is_sep {
                let next_is_sep = end == scan.len()
                    || scan[end] == b' '
                    || scan[end] == b'\t'
                    || scan[end] == b']';
                if next_is_sep && end - i >= 4 {
                    if let Some(lvl) = classify_level_token(&scan[i..end]) {
                        return Some(lvl);
                    }
                }
            }
            i = end;
            continue;
        }

        i += 1;
    }

    None
}

/// Zero-allocation O(1) log header parser.
/// Supports both standard (`2026-12-03 10:01:02.456 ERROR ...`) and bracketed
/// (`[2026-12-03 09:32:18.125] [svc] [thread] [TID: ...] [E] ...`) formats.
fn parse_header_bytes(line: &[u8]) -> Option<(&[u8], Option<HeaderLevel>)> {
    let (ts_start, has_bracket) = if line.first() == Some(&b'[') {
        (1usize, true)
    } else {
        (0usize, false)
    };

    if line.len() < ts_start + 19 {
        return None;
    }

    let s = &line[ts_start..];
    if !is_4_digits(&s[0..4])
        || s[4] != b'-'
        || !is_2_digits(&s[5..7])
        || s[7] != b'-'
        || !is_2_digits(&s[8..10])
        || (s[10] != b' ' && s[10] != b'T')
        || !is_2_digits(&s[11..13])
        || s[13] != b':'
        || !is_2_digits(&s[14..16])
        || s[16] != b':'
        || !is_2_digits(&s[17..19])
    {
        return None;
    }

    let mut ts_end = ts_start + 19;
    if ts_end < line.len() && (line[ts_end] == b'.' || line[ts_end] == b',') {
        let frac_start = ts_end + 1;
        let mut frac_end = frac_start;
        while frac_end < line.len() && line[frac_end].is_ascii_digit() && frac_end - frac_start < 9
        {
            frac_end += 1;
        }
        if frac_end > frac_start {
            ts_end = frac_end;
        }
    }

    let after_ts = if has_bracket {
        if ts_end < line.len() && line[ts_end] == b']' {
            ts_end + 1
        } else {
            return None;
        }
    } else if ts_end == line.len() || line[ts_end] == b' ' || line[ts_end] == b'\t' {
        ts_end
    } else {
        return None;
    };

    let ts_bytes = &line[ts_start..ts_end];
    let level = detect_header_level(&line[after_ts..]);
    Some((ts_bytes, level))
}

#[inline]
fn bytes_to_cow_str(bytes: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Ok(s) => Cow::Borrowed(s),
        Err(_) => String::from_utf8_lossy(bytes),
    }
}

/// 大日志文件流式解析与异常聚类总入口（前端左侧「异常列表」的数据来源）。
///
/// 整体处理流程：
/// 1. 按 512 KB 字节块 + `memchr` SIMD 切行，将每行交给 `process_line_bytes` 切分成报错事件；
/// 2. 每条报错事件结束时由 `flush_event` 提取「异常类型」、计算聚类指纹并累加出现次数 `count`；
/// 3. 全部扫描完成后，按 `count`（出现次数）降序 → `last_seen`（最近出现时间）降序排列，
///    并按 `max_clusters` 截断返回给前端展示。
pub fn parse_log_file<F>(
    path: &Path,
    package_prefix: &str,
    max_clusters: usize,
    mut on_progress: F,
) -> Result<LogScanResult, String>
where
    F: FnMut(ScanProgressEvent),
{
    let start = Instant::now();
    let locator = path.to_string_lossy();

    let (scan_core, truncated_warning) = log_source::with_log_reader(&locator, |reader, meta| {
        let total_bytes = meta.estimated_total_bytes;
        let file_name = meta.display_name.clone();
        let compressed_size_bytes = meta.compressed_size_bytes;

        let mut chunk = vec![0u8; READ_BUF_SIZE];
        let mut carry: Vec<u8> = Vec::with_capacity(4096);
        let mut bytes_read: u64 = 0;
        let mut total_lines: usize = 0;
        let mut total_error_events: usize = 0;
        let mut clusters_map: HashMap<String, ErrorCluster> = HashMap::new();
        let mut current_event = RawErrorEvent::default();
        let mut first_timestamp: Option<String> = None;
        let mut last_timestamp: Option<String> = None;

        let mut track_ts = |line: &[u8]| {
            if let Some((ts_bytes, _)) = parse_header_bytes(line) {
                let ts_str = bytes_to_cow_str(ts_bytes);
                if first_timestamp.is_none() {
                    first_timestamp = Some(ts_str.clone().into_owned());
                }
                last_timestamp = Some(ts_str.into_owned());
            }
        };

        loop {
            let n = reader
                .read(&mut chunk)
                .map_err(|e| format!("读取日志失败: {e}"))?;
            if n == 0 {
                if !carry.is_empty() {
                    total_lines += 1;
                    bytes_read += carry.len() as u64;
                    let line = strip_line_ending_and_bom(&carry, total_lines == 1);
                    track_ts(line);
                    process_line_bytes(
                        total_lines,
                        line,
                        package_prefix,
                        &mut current_event,
                        &mut clusters_map,
                        &mut total_error_events,
                    );
                    carry.clear();
                }
                break;
            }

            let buf = &chunk[..n];
            let mut start_pos = 0usize;

            for pos in memchr::memchr_iter(b'\n', buf) {
                total_lines += 1;
                if !carry.is_empty() {
                    carry.extend_from_slice(&buf[start_pos..=pos]);
                    bytes_read += carry.len() as u64;
                    let line = strip_line_ending_and_bom(&carry, total_lines == 1);
                    track_ts(line);
                    process_line_bytes(
                        total_lines,
                        line,
                        package_prefix,
                        &mut current_event,
                        &mut clusters_map,
                        &mut total_error_events,
                    );
                    carry.clear();
                } else {
                    let raw = &buf[start_pos..=pos];
                    bytes_read += raw.len() as u64;
                    let line = strip_line_ending_and_bom(raw, total_lines == 1);
                    track_ts(line);
                    process_line_bytes(
                        total_lines,
                        line,
                        package_prefix,
                        &mut current_event,
                        &mut clusters_map,
                        &mut total_error_events,
                    );
                }
                start_pos = pos + 1;

                if total_lines % 20_000 == 0 {
                    on_progress(ScanProgressEvent {
                        bytes_read,
                        total_bytes: total_bytes.max(bytes_read),
                        lines_scanned: total_lines,
                        clusters_found: clusters_map.len(),
                    });
                }
            }

            if start_pos < n {
                carry.extend_from_slice(&buf[start_pos..n]);
            }
        }

        if !current_event.is_empty() {
            flush_event(
                &current_event,
                package_prefix,
                &mut clusters_map,
                &mut total_error_events,
            );
        }

        let final_size = if !meta.is_compressed {
            total_bytes
        } else {
            bytes_read.max(total_bytes)
        };

        on_progress(ScanProgressEvent {
            bytes_read: final_size,
            total_bytes: final_size,
            lines_scanned: total_lines,
            clusters_found: clusters_map.len(),
        });

        let mut clusters: Vec<ErrorCluster> = clusters_map.into_values().collect();
        clusters.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| b.last_seen.cmp(&a.last_seen)));
        clusters.truncate(max_clusters.max(1));

        Ok((
            file_name,
            final_size,
            compressed_size_bytes,
            total_lines,
            total_error_events,
            clusters,
            first_timestamp,
            last_timestamp,
        ))
    })?;

    let (
        file_name,
        file_size_bytes,
        compressed_size_bytes,
        total_lines,
        total_error_events,
        clusters,
        first_timestamp,
        last_timestamp,
    ) = scan_core;

    Ok(LogScanResult {
        file_name,
        file_size_bytes,
        total_lines,
        elapsed_ms: start.elapsed().as_millis(),
        total_error_events,
        clusters,
        compressed_size_bytes,
        first_timestamp,
        last_timestamp,
        truncated_warning,
    })
}

pub fn parse_raw_text(
    text: &str,
    package_prefix: &str,
    max_clusters: usize,
) -> LogScanResult {
    let start = Instant::now();
    let mut total_lines = 0usize;
    let mut total_error_events = 0usize;
    let mut clusters_map: HashMap<String, ErrorCluster> = HashMap::new();
    let mut current_event = RawErrorEvent::default();

    let mut first_timestamp: Option<String> = None;
    let mut last_timestamp: Option<String> = None;

    for raw_line in text.lines() {
        total_lines += 1;
        let line = strip_line_ending_and_bom(raw_line.as_bytes(), total_lines == 1);
        if let Some((ts_bytes, _)) = parse_header_bytes(line) {
            let ts_str = bytes_to_cow_str(ts_bytes);
            if first_timestamp.is_none() {
                first_timestamp = Some(ts_str.clone().into_owned());
            }
            last_timestamp = Some(ts_str.into_owned());
        }
        process_line_bytes(
            total_lines,
            line,
            package_prefix,
            &mut current_event,
            &mut clusters_map,
            &mut total_error_events,
        );
    }

    if !current_event.is_empty() {
        flush_event(
            &current_event,
            package_prefix,
            &mut clusters_map,
            &mut total_error_events,
        );
    }

    let mut clusters: Vec<ErrorCluster> = clusters_map.into_values().collect();
    clusters.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| b.last_seen.cmp(&a.last_seen)));
    clusters.truncate(max_clusters.max(1));

    LogScanResult {
        file_name: "pasted-stacktrace.log".to_string(),
        file_size_bytes: text.len() as u64,
        total_lines,
        elapsed_ms: start.elapsed().as_millis(),
        total_error_events,
        clusters,
        compressed_size_bytes: None,
        first_timestamp,
        last_timestamp,
        truncated_warning: None,
    }
}

/// 逐行状态机：负责从原始日志流中切分出一条条完整的「报错事件」（`RawErrorEvent`）。
///
/// 切分与归属规则：
/// 1. **命中带时间戳的日志头**（由 `parse_header_bytes` 识别标准格式或 `[时间] ... [E]` 方括号格式）：
///    - 若之前有未结算的报错事件，先调用 `flush_event` 结算入桶；
///    - 若当前行是 `ERROR`/`FATAL`/`[E]`/`[F]` 级别，或行内包含 `Exception`，则开启新的报错事件。
/// 2. **非日志头行**（如 `\tat ...`、`Caused by:`、`Suppressed:`、`... 12 more` 或异常类名行）：
///    - 若当前正处于报错事件中，将其作为延续堆栈行追加（单条事件最多收 120 行），否则先结算旧事件；
///    - 若当前无活跃事件但直接命中异常类名或堆栈帧（如手动粘贴无时间戳堆栈），也开启新事件（时间标为 `"实时粘贴"`）。
fn process_line_bytes(
    line_number: usize,
    line: &[u8],
    package_prefix: &str,
    current_event: &mut RawErrorEvent,
    clusters_map: &mut HashMap<String, ErrorCluster>,
    total_error_events: &mut usize,
) {
    if let Some((ts_bytes, level)) = parse_header_bytes(line) {
        if !current_event.is_empty() {
            flush_event(current_event, package_prefix, clusters_map, total_error_events);
            *current_event = RawErrorEvent::default();
        }

        let is_error_level = matches!(level, Some(HeaderLevel::Error));
        if is_error_level || EXCEPTION_WORD_FINDER.find(line).is_some() {
            let line_str = bytes_to_cow_str(line);
            current_event.start_line = line_number;
            current_event.timestamp = String::from_utf8_lossy(ts_bytes).into_owned();
            current_event.is_error_level = is_error_level;
            current_event.trace_id = extract_trace_id(&line_str);
            current_event.lines.push(line_str.into_owned());
        }
        return;
    }

    let trimmed = trim_ascii_start(line);
    let is_at_frame = trimmed.starts_with(b"at ");
    let is_fast_continuation = line.starts_with(b"\t")
        || is_at_frame
        || line.starts_with(b"Caused by:")
        || line.starts_with(b"Suppressed:")
        || trimmed.starts_with(b"... ");

    if !current_event.is_empty() {
        let should_keep = if is_fast_continuation || current_event.lines.len() < 3 {
            true
        } else if EXCEPTION_HINT_AC.is_match(line) {
            let line_str = bytes_to_cow_str(line);
            EXCEPTION_HEADER_RE.is_match(&line_str)
        } else {
            false
        };

        if should_keep {
            if current_event.lines.len() < 120 {
                let line_str = bytes_to_cow_str(line);
                if current_event.trace_id.is_none() {
                    current_event.trace_id = extract_trace_id(&line_str);
                }
                current_event.lines.push(line_str.into_owned());
            }
        } else {
            flush_event(current_event, package_prefix, clusters_map, total_error_events);
            *current_event = RawErrorEvent::default();
        }
        return;
    }

    // Fast skip for non-header, non-exception lines when no error event is open
    let has_exc_hint = EXCEPTION_HINT_AC.is_match(line);
    if !has_exc_hint && !is_at_frame {
        return;
    }

    let line_str = bytes_to_cow_str(line);
    let matched = (has_exc_hint && EXCEPTION_HEADER_RE.is_match(&line_str))
        || (is_at_frame && STACK_FRAME_RE.is_match(&line_str));
    if matched {
        current_event.start_line = line_number;
        current_event.timestamp = "实时粘贴".to_string();
        current_event.is_error_level = false;
        current_event.trace_id = extract_trace_id(&line_str);
        current_event.lines.push(line_str.into_owned());
    }
}

fn matches_package_prefix(class_name: &str, package_prefix: &str) -> bool {
    package_prefix
        .split(|c| c == ',' || c == ';' || c == '\n')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .any(|prefix| class_name.starts_with(prefix))
}

fn extract_trace_id(line: &str) -> Option<String> {
    TRACE_ID_RE
        .captures(line)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

/// 核心统计函数：结算单条报错事件，提取「异常类型」并按聚类指纹累加「出现次数（如 ×5）」。
///
/// 1. **提取异常类型 (`exception_type`) 与业务堆栈帧**：
///    - 扫描事件内所有行，用 `EXCEPTION_HEADER_RE` 匹配以 `Exception` / `Error` / `Throwable` 结尾的类名；
///    - 遇到 `Caused by:` 时会覆盖外层包装异常，最终优先保留**最深层的根因异常**及其堆栈帧；
///    - 用 `STACK_FRAME_RE` 解析 `at 类.方法(文件:行号)`，并按用户配置的 `package_prefix` 标记业务帧 `is_business`；
///    - 若既无异常类名也无堆栈帧，但是 `ERROR`/`FATAL`/`[E]` 单行报错，则兜底归类为 `"ApplicationErrorLog"`。
///
/// 2. **生成聚类指纹 (`fingerprint`) —— 决定哪些报错算作“同一类”并合并计数**：
///    - 锚点优先级：最后一个 `Caused by:` 中的首个业务帧 → 全部堆栈中的首个业务帧 → 首个框架帧；
///    - **有堆栈锚点时**：指纹为 `短异常名@类名.方法名:行号`（同异常在不同类/行号会拆成不同卡片）；
///    - **无堆栈锚点时**：指纹为 `短异常名@标准化消息前64字符`（通过 `normalize_message` 生成）。
///
/// 3. **合并统计出现次数 (`count`)**：
///    - 以 `fingerprint` 作为 `clusters_map` 的 Key：
///      - 已存在同指纹聚类：`cluster.count += 1`，更新 `last_seen`（最近出现时间）、补充 `occurrence_lines` 和 `sample_trace_id`；
///      - 首次出现：创建新的 `ErrorCluster`（`count = 1`）。
fn flush_event(
    event: &RawErrorEvent,
    package_prefix: &str,
    clusters_map: &mut HashMap<String, ErrorCluster>,
    total_error_events: &mut usize,
) {
    let mut root_exception_type = String::new();
    let mut root_message = String::new();
    let mut all_frames: Vec<StackFrame> = Vec::new();
    let mut last_caused_by_frames: Vec<StackFrame> = Vec::new();
    let mut in_caused_by = false;

    for line in &event.lines {
        if EXCEPTION_HINT_AC.is_match(line.as_bytes()) {
            if let Some(caps) = EXCEPTION_HEADER_RE.captures(line.trim()) {
                let exc = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
                let msg = caps.get(2).map(|m| m.as_str()).unwrap_or("").trim();
                if !exc.is_empty() {
                    let is_caused = line.trim_start().starts_with("Caused by:");
                    if is_caused || root_exception_type.is_empty() {
                        root_exception_type = exc.to_string();
                        root_message = msg.to_string();
                        if is_caused {
                            in_caused_by = true;
                            last_caused_by_frames.clear();
                        }
                    }
                    continue;
                }
            }
        }
        if trim_ascii_start(line.as_bytes()).starts_with(b"at ") {
            if let Some(caps) = STACK_FRAME_RE.captures(line) {
                let class_name = caps.get(1).map(|m| m.as_str()).unwrap_or("").to_string();
                let method_name = caps.get(2).map(|m| m.as_str()).unwrap_or("").to_string();
                let file_name = caps.get(3).map(|m| m.as_str()).unwrap_or("").to_string();
                let line_number = caps
                    .get(4)
                    .and_then(|m| m.as_str().parse::<usize>().ok());
                let is_business = matches_package_prefix(&class_name, package_prefix);

                let frame = StackFrame {
                    class_name,
                    method_name,
                    file_name,
                    line_number,
                    raw_line: line.trim().to_string(),
                    is_business,
                };
                if in_caused_by {
                    last_caused_by_frames.push(frame.clone());
                }
                all_frames.push(frame);
            }
        }
    }

    let mut cluster_kind = "stack_exception".to_string();
    let mut log_level = if event.is_error_level {
        "ERROR".to_string()
    } else {
        String::new()
    };
    let mut biz_code: Option<String> = None;
    let mut biz_msg: Option<String> = None;
    let mut source_location: Option<String> = None;
    let mut soft_fingerprint: Option<String> = None;

    if root_exception_type.is_empty() && all_frames.is_empty() {
        // Non-stack ERROR / [E] log: strip structured header, extract business error code & synthetic source frame
        if let Some(first) = event.lines.first() {
            if !event.is_error_level && !first.contains("ERROR") && !first.contains("FATAL") {
                return;
            }
            let header = soft_error::parse_structured_header(first);
            if !header.log_level.is_empty() {
                log_level = header.log_level.clone();
            } else {
                log_level = "ERROR".to_string();
            }
            source_location = header.source_location.clone();

            let mut effective_body = if header.body.is_empty() {
                first.trim().to_string()
            } else {
                header.body.clone()
            };
            if event.lines.len() > 1 {
                for extra in event.lines.iter().skip(1) {
                    let t = extra.trim();
                    if !t.is_empty() {
                        effective_body.push(' ');
                        effective_body.push_str(t);
                    }
                }
            }

            let info = soft_error::extract_soft_error_info(&effective_body);
            if let Some(synth_frame) = soft_error::build_synthetic_frame(&header, package_prefix) {
                all_frames.push(synth_frame);
            }

            biz_code = info.biz_code;
            biz_msg = info.biz_msg;

            let loc_key = source_location.as_deref().unwrap_or("-");
            let msg_for_norm = biz_msg
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&effective_body);
            let norm = soft_error::normalize_soft_message(msg_for_norm);

            if let Some(ref code) = biz_code {
                cluster_kind = "soft_biz_error".to_string();
                root_exception_type = format!("BizError[{code}]");
                soft_fingerprint = Some(format!("SoftBiz@{loc_key}@{code}@{norm}"));
            } else {
                cluster_kind = "app_error".to_string();
                root_exception_type = match &source_location {
                    Some(loc) => format!("AppError[{loc}]"),
                    None => "ApplicationErrorLog".to_string(),
                };
                soft_fingerprint = Some(format!("AppError@{loc_key}@{norm}"));
            }

            root_message = effective_body.chars().take(220).collect();
        } else {
            return;
        }
    }

    *total_error_events += 1;

    let preferred_frames = if !last_caused_by_frames.is_empty() {
        &last_caused_by_frames
    } else {
        &all_frames
    };

    let business_frame = preferred_frames
        .iter()
        .find(|f| f.is_business)
        .or_else(|| all_frames.iter().find(|f| f.is_business))
        .cloned();

    let anchor = business_frame
        .as_ref()
        .or_else(|| preferred_frames.first())
        .or_else(|| all_frames.first());

    let short_exc = root_exception_type
        .rsplit('.')
        .next()
        .unwrap_or(&root_exception_type);

    let fingerprint = if let Some(sf) = soft_fingerprint {
        sf
    } else {
        match anchor {
            Some(f) => format!(
                "{}@{}.{}:{}",
                short_exc,
                f.class_name,
                f.method_name,
                f.line_number.unwrap_or(0)
            ),
            None => format!("{}@{}", short_exc, normalize_message(&root_message)),
        }
    };

    let ts = if event.timestamp.is_empty() {
        "未知时间".to_string()
    } else {
        event.timestamp.clone()
    };

    clusters_map
        .entry(fingerprint.clone())
        .and_modify(|cluster| {
            cluster.count += 1;
            if event.start_line > 0
                && cluster.occurrence_lines.len() < MAX_CLUSTER_OCCURRENCE_LINES
            {
                cluster.occurrence_lines.push(event.start_line);
            }
            if ts > cluster.last_seen {
                cluster.last_seen = ts.clone();
            }
            if cluster.sample_trace_id.is_none() && event.trace_id.is_some() {
                cluster.sample_trace_id = event.trace_id.clone();
            }
        })
        .or_insert_with(|| {
            let mut filtered_frames: Vec<StackFrame> = all_frames
                .iter()
                .filter(|f| f.is_business)
                .take(8)
                .cloned()
                .collect();
            if filtered_frames.is_empty() {
                filtered_frames = all_frames.iter().take(6).cloned().collect();
            }
            let raw_sample = event.lines.join("\n");
            ErrorCluster {
                id: format!("err_{:x}", simple_hash(&fingerprint)),
                fingerprint,
                exception_type: root_exception_type,
                message: root_message,
                count: 1,
                first_seen: ts.clone(),
                last_seen: ts,
                sample_trace_id: event.trace_id.clone(),
                business_frame,
                frames: filtered_frames,
                raw_sample,
                occurrence_lines: if event.start_line > 0 {
                    vec![event.start_line]
                } else {
                    Vec::new()
                },
                cluster_kind,
                log_level,
                biz_code,
                biz_msg,
                source_location,
            }
        });
}

/// 无堆栈报错时的消息标准化辅助函数：
/// 截取前 64 个字符并压缩连续空白，用于拼接兜底聚类指纹（`短异常名@消息摘要`）。
fn normalize_message(msg: &str) -> String {
    let trimmed: String = msg.chars().take(64).collect();
    trimmed
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn simple_hash(s: &str) -> u64 {
    let mut hash: u64 = 14695981039346656037;
    for b in s.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;

    #[test]
    fn clusters_repeated_java_exceptions_and_picks_caused_by() {
        let sample = r#"2026-12-03 10:01:00.123 INFO  [http-nio-8080-exec-1] com.bosssoft.expense.Web - ok
2026-12-03 10:01:02.456 ERROR [http-nio-8080-exec-2] traceId=tr-998877 com.bosssoft.expense.ExpenseController - submit failed
org.springframework.web.util.NestedServletException: Request processing failed
	at org.springframework.web.servlet.FrameworkServlet.processRequest(FrameworkServlet.java:1014)
Caused by: java.lang.NullPointerException: Cannot invoke "java.math.BigDecimal.compareTo(java.math.BigDecimal)" because "budgetLimit" is null
	at com.bosssoft.expense.service.ExpenseAuditService.checkBudget(ExpenseAuditService.java:42)
	at com.bosssoft.expense.controller.ExpenseController.submit(ExpenseController.java:28)
2026-12-03 10:02:05.789 ERROR [http-nio-8080-exec-3] traceId=tr-998878 com.bosssoft.expense.ExpenseController - submit failed
java.lang.NullPointerException: Cannot invoke "java.math.BigDecimal.compareTo(java.math.BigDecimal)" because "budgetLimit" is null
	at com.bosssoft.expense.service.ExpenseAuditService.checkBudget(ExpenseAuditService.java:42)
	at com.bosssoft.expense.controller.ExpenseController.submit(ExpenseController.java:28)
"#;

        let res = parse_raw_text(sample, "com.bosssoft", 20);
        assert_eq!(res.total_error_events, 2);
        assert_eq!(res.clusters.len(), 1);
        let c = &res.clusters[0];
        assert_eq!(c.count, 2);
        assert_eq!(c.occurrence_lines, vec![2, 8]);
        assert_eq!(c.exception_type, "java.lang.NullPointerException");
        assert_eq!(c.sample_trace_id.as_deref(), Some("tr-998877"));
        let bf = c.business_frame.as_ref().expect("should find business frame");
        assert_eq!(bf.class_name, "com.bosssoft.expense.service.ExpenseAuditService");
        assert_eq!(bf.line_number, Some(42));
    }

    #[test]
    fn parses_bracketed_production_log_timestamps_and_skips_info_json() {
        let sample = "\u{FEFF}[2026-12-03 09:32:18.125] [certificate-reimburse-assembly-server] [http-nio-8080-exec-8] [TID: 1d0656e3bc6147c8] [I] [ReimburseServiceImpl:107] 直通报销入参:{\"status\":\"ERROR\",\"agencyId\":\"576697\"}\r\n\
[2026-12-03 09:32:18.663] [certificate-reimburse-assembly-server] [http-nio-8080-exec-8] [TID: 1d0656e3bc6147c8] [E] [BeforeEventAdapterImpl:83] 关联报销失败\r\n\
com.bosssoft.expense.FeignInvokeException: 劳务费不能重复报销\r\n\
\tat com.bosssoft.expense.adapter.BeforeEventAdapterImpl.relateReimburse(BeforeEventAdapterImpl.java:83)\r\n\
[2026-12-03 09:32:19.001] [certificate-reimburse-assembly-server] [http-nio-8080-exec-9] [TID: 2f99887766554433] [I] [ReimburseServiceImpl:120] 正常结束\r\n";

        let tmp = env::temp_dir().join("log_pilot_bracket_parser_test.log");
        fs::write(&tmp, sample).unwrap();

        let res = parse_log_file(&tmp, "com.bosssoft", 20, |_| {}).unwrap();
        let _ = fs::remove_file(&tmp);

        assert_eq!(res.total_lines, 5);
        assert_eq!(res.total_error_events, 1);
        assert_eq!(res.clusters.len(), 1);
        let c = &res.clusters[0];
        assert_eq!(c.occurrence_lines, vec![2]);
        assert_eq!(c.first_seen, "2026-12-03 09:32:18.663");
        assert_eq!(c.last_seen, "2026-12-03 09:32:18.663");
        assert_eq!(c.sample_trace_id.as_deref(), Some("1d0656e3bc6147c8"));
        assert_eq!(c.exception_type, "com.bosssoft.expense.FeignInvokeException");
    }

    #[test]
    fn clusters_bracketed_non_stack_soft_errors_and_skips_info_lines() {
        let sample = "\
[2026-12-05 08:10:20.111] [budget-sync-worker] [http-nio-8080-exec-12] [TID: req-0000111122223333] [I] [ExpenseHandler:100] 业务返回: {\"code\":\"500\",\"msg\":\"预算余额不足\"}\n\
[2026-12-05 08:10:25.591] [budget-sync-worker] [http-nio-8080-exec-19] [TID: req-7f562b62498c5c4e] [E] [ExpenseHandler:174] 第三方支付网关回调验签失败, orderNo=PAY2026120599182, remoteIp=192.168.10.55, code=SIGN_MISMATCH\n\
[2026-12-05 08:11:02.104] [budget-sync-worker] [http-nio-8080-exec-03] [TID: req-9a112c8810aa3311] [E] [ExpenseHandler:174] 第三方支付网关回调验签失败, orderNo=PAY2026120599999, remoteIp=10.10.1.2, code=SIGN_MISMATCH\n\
[2026-12-05 08:12:10.005] [budget-sync-worker] [http-nio-8080-exec-08] [TID: req-5c5c5c5c5c5c5c5c] [E] [ExpenseHandler:116] 调用预算接口失败: {\"code\":\"500\",\"msg\":\"预算余额不足\",\"billNo\":\"BX2026120500812\"}\n\
[2026-12-05 08:12:45.999] [budget-sync-worker] [http-nio-8080-exec-09] [TID: req-6d6d6d6d6d6d6d6d] [E] [ExpenseHandler:116] 调用预算接口失败: {\"code\":\"500\",\"msg\":\"预算余额不足\",\"billNo\":\"BX2026120500999\"}\n";

        let res = parse_raw_text(sample, "com.bosssoft", 20);
        // INFO line must be ignored; 4 [E] lines cluster into 2 soft error clusters of count 2 each
        assert_eq!(res.total_error_events, 4);
        assert_eq!(res.clusters.len(), 2);

        let sign_cluster = res
            .clusters
            .iter()
            .find(|c| c.biz_code.as_deref() == Some("SIGN_MISMATCH"))
            .expect("should find SIGN_MISMATCH cluster");
        assert_eq!(sign_cluster.count, 2);
        assert_eq!(sign_cluster.cluster_kind, "soft_biz_error");
        assert_eq!(sign_cluster.source_location.as_deref(), Some("ExpenseHandler:174"));
        assert!(!sign_cluster.message.starts_with("[2026-12-05"));
        let bf = sign_cluster
            .business_frame
            .as_ref()
            .expect("should synthesize frame from [ExpenseHandler:174]");
        assert_eq!(bf.file_name, "ExpenseHandler.java");
        assert_eq!(bf.line_number, Some(174));

        let budget_cluster = res
            .clusters
            .iter()
            .find(|c| c.biz_code.as_deref() == Some("500"))
            .expect("should find code=500 cluster");
        assert_eq!(budget_cluster.count, 2);
        assert_eq!(budget_cluster.biz_msg.as_deref(), Some("预算余额不足"));
        assert_eq!(budget_cluster.source_location.as_deref(), Some("ExpenseHandler:116"));
    }
}
