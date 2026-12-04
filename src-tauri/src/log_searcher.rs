use crate::models::{LogContextLine, LogContextResult, LogSearchMatch, LogSearchResult};
use regex::{Regex, RegexBuilder};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::Instant;

const MAX_DISPLAY_CHARS: usize = 4000;

fn build_search_regex(query: &str, case_sensitive: bool, use_regex: bool) -> Result<Regex, String> {
    let trimmed = query;
    if trimmed.is_empty() {
        return Err("搜索关键字不能为空".to_string());
    }
    let pattern = if use_regex {
        trimmed.to_string()
    } else {
        regex::escape(trimmed)
    };
    RegexBuilder::new(&pattern)
        .case_insensitive(!case_sensitive)
        .size_limit(10 * 1024 * 1024)
        .build()
        .map_err(|e| format!("无效的正则表达式: {e}"))
}

fn clean_line_bytes(buf: &[u8], is_first_line: bool) -> String {
    let mut slice = buf;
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
    match std::str::from_utf8(slice) {
        Ok(s) => s.to_string(),
        Err(_) => String::from_utf8_lossy(slice).into_owned(),
    }
}

fn cap_display_line(line: &str) -> String {
    if line.chars().count() <= MAX_DISPLAY_CHARS {
        return line.to_string();
    }
    let truncated: String = line.chars().take(MAX_DISPLAY_CHARS).collect();
    format!("{truncated}...")
}

fn find_utf16_ranges(line: &str, re: &Regex) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut last_byte = 0usize;
    let mut utf16_pos = 0usize;

    for m in re.find_iter(line) {
        if m.start() == m.end() {
            continue;
        }
        utf16_pos += line[last_byte..m.start()].encode_utf16().count();
        let start_u16 = utf16_pos;
        let len_u16 = line[m.start()..m.end()].encode_utf16().count();
        utf16_pos += len_u16;
        last_byte = m.end();
        ranges.push((start_u16, start_u16 + len_u16));
    }

    ranges
}

pub fn search_log_file(
    path: &Path,
    query: &str,
    case_sensitive: bool,
    use_regex: bool,
    max_results: usize,
) -> Result<LogSearchResult, String> {
    let re = build_search_regex(query, case_sensitive, use_regex)?;
    let start = Instant::now();
    let file = File::open(path).map_err(|e| format!("无法打开日志文件: {e}"))?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut buf = Vec::with_capacity(1024);
    let cap = max_results.clamp(1, 2000);

    let mut line_number = 0usize;
    let mut total_matches = 0usize;
    let mut matched_lines = 0usize;
    let mut matches = Vec::new();
    let mut truncated = false;

    loop {
        buf.clear();
        let n = reader
            .read_until(b'\n', &mut buf)
            .map_err(|e| format!("读取日志文件失败: {e}"))?;
        if n == 0 {
            break;
        }
        line_number += 1;
        let line = clean_line_bytes(&buf, line_number == 1);
        let hit_count = re.find_iter(&line).filter(|m| m.start() < m.end()).count();
        if hit_count > 0 {
            total_matches += hit_count;
            matched_lines += 1;
            if matches.len() < cap {
                let display = cap_display_line(&line);
                let ranges = find_utf16_ranges(&display, &re);
                matches.push(LogSearchMatch {
                    line_number,
                    content: display,
                    ranges,
                });
            } else {
                truncated = true;
            }
        }
    }

    Ok(LogSearchResult {
        query: query.to_string(),
        total_matches,
        matched_lines,
        truncated,
        elapsed_ms: start.elapsed().as_millis(),
        matches,
    })
}

pub fn search_raw_text(
    raw_text: &str,
    query: &str,
    case_sensitive: bool,
    use_regex: bool,
    max_results: usize,
) -> Result<LogSearchResult, String> {
    let re = build_search_regex(query, case_sensitive, use_regex)?;
    let start = Instant::now();
    let cap = max_results.clamp(1, 2000);

    let mut total_matches = 0usize;
    let mut matched_lines = 0usize;
    let mut matches = Vec::new();
    let mut truncated = false;

    for (idx, raw_line) in raw_text.lines().enumerate() {
        let line_number = idx + 1;
        let line = if line_number == 1 {
            raw_line.trim_start_matches('\u{FEFF}')
        } else {
            raw_line
        };
        let hit_count = re.find_iter(line).filter(|m| m.start() < m.end()).count();
        if hit_count > 0 {
            total_matches += hit_count;
            matched_lines += 1;
            if matches.len() < cap {
                let display = cap_display_line(line);
                let ranges = find_utf16_ranges(&display, &re);
                matches.push(LogSearchMatch {
                    line_number,
                    content: display,
                    ranges,
                });
            } else {
                truncated = true;
            }
        }
    }

    Ok(LogSearchResult {
        query: query.to_string(),
        total_matches,
        matched_lines,
        truncated,
        elapsed_ms: start.elapsed().as_millis(),
        matches,
    })
}

pub fn read_file_context(
    path: &Path,
    target_line: usize,
    before_lines: usize,
    after_lines: usize,
    query: Option<&str>,
    case_sensitive: bool,
    use_regex: bool,
) -> Result<LogContextResult, String> {
    let re = match query {
        Some(q) if !q.is_empty() => Some(build_search_regex(q, case_sensitive, use_regex)?),
        _ => None,
    };
    let safe_target = target_line.max(1);
    let start_line = safe_target.saturating_sub(before_lines).max(1);
    let end_line = safe_target.saturating_add(after_lines);

    let file = File::open(path).map_err(|e| format!("无法打开日志文件: {e}"))?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut buf = Vec::with_capacity(1024);

    let mut current_line = 0usize;
    let mut lines = Vec::new();
    let mut has_more_after = false;

    loop {
        buf.clear();
        let n = reader
            .read_until(b'\n', &mut buf)
            .map_err(|e| format!("读取日志上下文失败: {e}"))?;
        if n == 0 {
            break;
        }
        current_line += 1;
        if current_line < start_line {
            continue;
        }
        if current_line > end_line {
            has_more_after = true;
            break;
        }
        let line = clean_line_bytes(&buf, current_line == 1);
        let display = cap_display_line(&line);
        let ranges = re
            .as_ref()
            .map(|r| find_utf16_ranges(&display, r))
            .unwrap_or_default();
        lines.push(LogContextLine {
            line_number: current_line,
            content: display,
            is_target: current_line == safe_target,
            ranges,
        });
    }

    let actual_start = lines.first().map(|l| l.line_number).unwrap_or(start_line);
    let actual_end = lines.last().map(|l| l.line_number).unwrap_or(actual_start);

    Ok(LogContextResult {
        target_line: safe_target,
        start_line: actual_start,
        end_line: actual_end,
        total_lines: current_line,
        has_more_before: actual_start > 1,
        has_more_after,
        lines,
    })
}

pub fn read_raw_text_context(
    raw_text: &str,
    target_line: usize,
    before_lines: usize,
    after_lines: usize,
    query: Option<&str>,
    case_sensitive: bool,
    use_regex: bool,
) -> Result<LogContextResult, String> {
    let re = match query {
        Some(q) if !q.is_empty() => Some(build_search_regex(q, case_sensitive, use_regex)?),
        _ => None,
    };
    let safe_target = target_line.max(1);
    let start_line = safe_target.saturating_sub(before_lines).max(1);
    let end_line = safe_target.saturating_add(after_lines);

    let mut lines = Vec::new();
    let mut total_lines = 0usize;
    let mut has_more_after = false;

    for (idx, raw_line) in raw_text.lines().enumerate() {
        let line_number = idx + 1;
        total_lines = line_number;
        if line_number < start_line {
            continue;
        }
        if line_number > end_line {
            has_more_after = true;
            break;
        }
        let cleaned = if line_number == 1 {
            raw_line.trim_start_matches('\u{FEFF}')
        } else {
            raw_line
        };
        let display = cap_display_line(cleaned);
        let ranges = re
            .as_ref()
            .map(|r| find_utf16_ranges(&display, r))
            .unwrap_or_default();
        lines.push(LogContextLine {
            line_number,
            content: display,
            is_target: line_number == safe_target,
            ranges,
        });
    }

    let actual_start = lines.first().map(|l| l.line_number).unwrap_or(start_line);
    let actual_end = lines.last().map(|l| l.line_number).unwrap_or(actual_start);

    Ok(LogContextResult {
        target_line: safe_target,
        start_line: actual_start,
        end_line: actual_end,
        total_lines,
        has_more_before: actual_start > 1,
        has_more_after,
        lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;

    #[test]
    fn searches_chinese_keywords_with_exact_utf16_ranges() {
        let log = "\u{FEFF}2026-11-19 INFO 启动服务\r\n2026-11-19 ERROR 查询不到经济事项 [5956] 再次查询不到经济事项\r\n\tat com.bosssoft.Test.run(Test.java:10)\r\n";
        let res = search_raw_text(log, "查询不到经济事项", false, false, 100).unwrap();
        assert_eq!(res.matched_lines, 1);
        assert_eq!(res.total_matches, 2);
        assert_eq!(res.matches[0].line_number, 2);
        assert_eq!(res.matches[0].ranges.len(), 2);

        let u16s: Vec<u16> = res.matches[0].content.encode_utf16().collect();
        let (s0, e0) = res.matches[0].ranges[0];
        let matched_text = String::from_utf16(&u16s[s0..e0]).unwrap();
        assert_eq!(matched_text, "查询不到经济事项");
    }

    #[test]
    fn reads_file_context_window_around_target_line() {
        let tmp = env::temp_dir().join("log_pilot_search_ctx_test.log");
        let mut content = String::new();
        for i in 1..=20 {
            content.push_str(&format!("line {i}: sample log text\r\n"));
        }
        fs::write(&tmp, &content).unwrap();

        let ctx = read_file_context(&tmp, 10, 2, 3, Some("line 10"), false, false).unwrap();
        assert_eq!(ctx.start_line, 8);
        assert_eq!(ctx.end_line, 13);
        assert!(ctx.has_more_before);
        assert!(ctx.has_more_after);
        assert_eq!(ctx.lines.len(), 6);
        assert!(ctx.lines[2].is_target);
        assert_eq!(ctx.lines[2].line_number, 10);
        assert_eq!(ctx.lines[2].ranges.len(), 1);

        let _ = fs::remove_file(&tmp);
    }
}
