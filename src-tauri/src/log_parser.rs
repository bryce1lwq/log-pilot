use crate::models::{ErrorCluster, LogScanResult, ScanProgressEvent, StackFrame};
use regex::Regex;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::LazyLock;
use std::time::Instant;

static TIMESTAMP_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\d{4}-\d{2}-\d{2}[T\s]\d{2}:\d{2}:\d{2}(?:[.,]\d{3})?)\s+([A-Z]+)\b").unwrap()
});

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

#[derive(Default)]
struct RawErrorEvent {
    timestamp: String,
    trace_id: Option<String>,
    lines: Vec<String>,
}

impl RawErrorEvent {
    fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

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
    let file = File::open(path).map_err(|e| format!("无法打开日志文件: {e}"))?;
    let total_bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "unknown.log".to_string());

    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut line_buf = String::with_capacity(512);
    let mut bytes_read: u64 = 0;
    let mut total_lines: usize = 0;
    let mut total_error_events: usize = 0;
    let mut clusters_map: HashMap<String, ErrorCluster> = HashMap::new();
    let mut current_event = RawErrorEvent::default();

    loop {
        line_buf.clear();
        let n = reader
            .read_line(&mut line_buf)
            .map_err(|e| format!("读取日志失败: {e}"))?;
        if n == 0 {
            break;
        }
        bytes_read += n as u64;
        total_lines += 1;

        let line = line_buf.trim_end_matches(&['\r', '\n'][..]);
        process_line(
            line,
            package_prefix,
            &mut current_event,
            &mut clusters_map,
            &mut total_error_events,
        );

        if total_lines % 20_000 == 0 {
            on_progress(ScanProgressEvent {
                bytes_read,
                total_bytes,
                lines_scanned: total_lines,
                clusters_found: clusters_map.len(),
            });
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

    on_progress(ScanProgressEvent {
        bytes_read: total_bytes,
        total_bytes,
        lines_scanned: total_lines,
        clusters_found: clusters_map.len(),
    });

    let mut clusters: Vec<ErrorCluster> = clusters_map.into_values().collect();
    clusters.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| b.last_seen.cmp(&a.last_seen)));
    clusters.truncate(max_clusters.max(1));

    Ok(LogScanResult {
        file_name,
        file_size_bytes: total_bytes,
        total_lines,
        elapsed_ms: start.elapsed().as_millis(),
        total_error_events,
        clusters,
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

    for line in text.lines() {
        total_lines += 1;
        process_line(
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
    }
}

fn process_line(
    line: &str,
    package_prefix: &str,
    current_event: &mut RawErrorEvent,
    clusters_map: &mut HashMap<String, ErrorCluster>,
    total_error_events: &mut usize,
) {
    if let Some(caps) = TIMESTAMP_LINE_RE.captures(line) {
        if !current_event.is_empty() {
            flush_event(current_event, package_prefix, clusters_map, total_error_events);
            *current_event = RawErrorEvent::default();
        }
        let ts = caps.get(1).map(|m| m.as_str()).unwrap_or("").to_string();
        let level = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        if level == "ERROR" || level == "FATAL" || line.contains("Exception") {
            current_event.timestamp = ts;
            current_event.trace_id = extract_trace_id(line);
            current_event.lines.push(line.to_string());
        }
        return;
    }

    let is_continuation = line.starts_with('\t')
        || line.starts_with("    at ")
        || line.starts_with("at ")
        || line.starts_with("Caused by:")
        || line.starts_with("Suppressed:")
        || line.trim_start().starts_with("... ")
        || EXCEPTION_HEADER_RE.is_match(line);

    if !current_event.is_empty() {
        if is_continuation || current_event.lines.len() < 3 {
            if current_event.lines.len() < 120 {
                if current_event.trace_id.is_none() {
                    current_event.trace_id = extract_trace_id(line);
                }
                current_event.lines.push(line.to_string());
            }
        } else {
            flush_event(current_event, package_prefix, clusters_map, total_error_events);
            *current_event = RawErrorEvent::default();
        }
    } else if EXCEPTION_HEADER_RE.is_match(line) || STACK_FRAME_RE.is_match(line) {
        current_event.timestamp = "实时粘贴".to_string();
        current_event.trace_id = extract_trace_id(line);
        current_event.lines.push(line.to_string());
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
            }
        } else if let Some(caps) = STACK_FRAME_RE.captures(line) {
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

    if root_exception_type.is_empty() && all_frames.is_empty() {
        // Check if it is an ERROR log line with meaningful message
        if let Some(first) = event.lines.first() {
            if !first.contains("ERROR") && !first.contains("FATAL") {
                return;
            }
            root_exception_type = "ApplicationErrorLog".to_string();
            root_message = first.chars().take(180).collect();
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

    let fingerprint = match anchor {
        Some(f) => format!(
            "{}@{}.{}:{}",
            short_exc,
            f.class_name,
            f.method_name,
            f.line_number.unwrap_or(0)
        ),
        None => format!("{}@{}", short_exc, normalize_message(&root_message)),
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
            }
        });
}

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
        assert_eq!(c.exception_type, "java.lang.NullPointerException");
        assert_eq!(c.sample_trace_id.as_deref(), Some("tr-998877"));
        let bf = c.business_frame.as_ref().expect("should find business frame");
        assert_eq!(bf.class_name, "com.bosssoft.expense.service.ExpenseAuditService");
        assert_eq!(bf.line_number, Some(42));
    }
}
