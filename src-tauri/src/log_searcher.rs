use crate::models::{
    ExportLogResult, HighlightSpan, LogContextLine, LogContextResult, LogSearchMatch,
    LogSearchResult,
};
use regex::{Regex, RegexBuilder};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::sync::LazyLock;
use std::time::Instant;

const MAX_DISPLAY_CHARS: usize = 4000;
const COLOR_PALETTE_SIZE: usize = 5;

static HEADER_TS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\[?(?:(\d{4}-\d{2}-\d{2})[T\s])?(\d{2}:\d{2}:\d{2})(?:[.,]\d{1,6})?\]?").unwrap()
});

static LEVEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^|\s|\[)(FATAL|ERROR|WARN(?:ING)?|INFO|DEBUG|TRACE)(?:\s|\]|$)|\[(F|E|W|I|D|T)\]",
    )
    .unwrap()
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
}

impl LogLevel {
    fn from_filter(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "ERROR" | "FATAL" | "E" | "F" => Some(Self::Error),
            "WARN" | "WARNING" | "W" => Some(Self::Warn),
            "INFO" | "I" => Some(Self::Info),
            "DEBUG" | "TRACE" | "D" | "T" => Some(Self::Debug),
            _ => None,
        }
    }

    fn detect_in_line(line: &str) -> Option<Self> {
        let caps = LEVEL_RE.captures(line)?;
        let token = caps
            .get(1)
            .or_else(|| caps.get(2))
            .map(|m| m.as_str())
            .unwrap_or("");
        Self::from_filter(token)
    }
}

#[derive(Debug, Clone, Default)]
pub struct SearchFilterOptions {
    pub case_sensitive: bool,
    pub use_regex: bool,
    pub level: Option<String>,
    pub exclude_query: Option<String>,
    pub time_start: Option<String>,
    pub time_end: Option<String>,
    pub max_results: usize,
}

#[derive(Debug, Clone)]
struct LineTimestamp {
    date: Option<String>,
    time: String, // HH:MM:SS
}

impl LineTimestamp {
    fn detect(line: &str) -> Option<Self> {
        let caps = HEADER_TS_RE.captures(line)?;
        let date = caps.get(1).map(|m| m.as_str().to_string());
        let time = caps.get(2)?.as_str().to_string();
        Some(Self { date, time })
    }

    fn full_key(&self) -> String {
        match &self.date {
            Some(d) => format!("{d} {}", self.time),
            None => self.time.clone(),
        }
    }
}

#[derive(Debug, Clone)]
struct TimeBound {
    has_date: bool,
    value: String,
}

fn parse_time_bound(raw: &str, is_end: bool) -> Result<Option<TimeBound>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let normalized = trimmed.replace('T', " ");
    let parts: Vec<&str> = normalized.split_whitespace().collect();
    let (date_opt, time_part) = match parts.as_slice() {
        [t] => (None, *t),
        [d, t] => {
            if d.len() != 10 || d.as_bytes()[4] != b'-' || d.as_bytes()[7] != b'-' {
                return Err(format!(
                    "时间格式无效: {trimmed}（示例：10:30 或 2026-11-19 10:30:00）"
                ));
            }
            (Some(*d), *t)
        }
        _ => {
            return Err(format!(
                "时间格式无效: {trimmed}（示例：10:30 或 10:30:00）"
            ));
        }
    };

    let segs: Vec<&str> = time_part.split(':').collect();
    let formatted_time = match segs.as_slice() {
        [h, m] if h.len() == 2 && m.len() == 2 => {
            let sec = if is_end { "59" } else { "00" };
            format!("{h}:{m}:{sec}")
        }
        [h, m, s] if h.len() == 2 && m.len() == 2 && s.len() >= 2 => {
            format!("{h}:{m}:{}", &s[..2])
        }
        _ => {
            return Err(format!(
                "时间格式无效: {trimmed}（示例：10:30 或 10:30:00）"
            ));
        }
    };

    if !formatted_time
        .chars()
        .all(|c| c.is_ascii_digit() || c == ':')
    {
        return Err(format!("时间格式无效: {trimmed}"));
    }

    Ok(Some(match date_opt {
        Some(d) => TimeBound {
            has_date: true,
            value: format!("{d} {formatted_time}"),
        },
        None => TimeBound {
            has_date: false,
            value: formatted_time,
        },
    }))
}

fn matches_time_bounds(
    ts: Option<&LineTimestamp>,
    start: Option<&TimeBound>,
    end: Option<&TimeBound>,
) -> bool {
    if start.is_none() && end.is_none() {
        return true;
    }
    let Some(ts) = ts else {
        return false;
    };
    if let Some(s) = start {
        let lhs = if s.has_date && ts.date.is_some() {
            ts.full_key()
        } else {
            ts.time.clone()
        };
        if lhs.as_str() < s.value.as_str() {
            return false;
        }
    }
    if let Some(e) = end {
        let lhs = if e.has_date && ts.date.is_some() {
            ts.full_key()
        } else {
            ts.time.clone()
        };
        if lhs.as_str() > e.value.as_str() {
            return false;
        }
    }
    true
}

/// Splits top-level `|` branches in a regex pattern (respecting `(...)`, `[...]`, and `\` escapes)
fn split_top_level_alternation(pattern: &str) -> Vec<String> {
    let mut branches = Vec::new();
    let mut current = String::new();
    let mut paren_depth = 0usize;
    let mut in_bracket = false;
    let mut escaped = false;

    for ch in pattern.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            current.push(ch);
            escaped = true;
            continue;
        }
        if in_bracket {
            current.push(ch);
            if ch == ']' {
                in_bracket = false;
            }
            continue;
        }
        match ch {
            '[' => {
                in_bracket = true;
                current.push(ch);
            }
            '(' => {
                paren_depth += 1;
                current.push(ch);
            }
            ')' => {
                paren_depth = paren_depth.saturating_sub(1);
                current.push(ch);
            }
            '|' if paren_depth == 0 => {
                if !current.is_empty() {
                    branches.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        branches.push(current);
    }
    branches
}

struct MultiTermMatcher {
    regex: Regex,
    terms: Vec<String>,
    /// Capture group indices (1-based) corresponding to each term, when multi-color is active
    group_indices: Vec<usize>,
}

impl MultiTermMatcher {
    fn build(query: &str, case_sensitive: bool, use_regex: bool) -> Result<Self, String> {
        if query.is_empty() {
            return Err("搜索关键字不能为空".to_string());
        }

        if !use_regex {
            let mut terms: Vec<String> = query
                .split('|')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if terms.is_empty() {
                terms.push(query.to_string());
            }

            let combined = terms
                .iter()
                .map(|t| format!("({})", regex::escape(t)))
                .collect::<Vec<_>>()
                .join("|");
            let regex = RegexBuilder::new(&combined)
                .case_insensitive(!case_sensitive)
                .size_limit(10 * 1024 * 1024)
                .build()
                .map_err(|e| format!("构造搜索匹配器失败: {e}"))?;
            let group_indices = (1..=terms.len()).collect();
            return Ok(Self {
                regex,
                terms,
                group_indices,
            });
        }

        // Regex mode: try splitting top-level `|` branches into named groups for multi-color highlighting
        let branches = split_top_level_alternation(query);
        if branches.len() > 1 {
            let combined = branches
                .iter()
                .enumerate()
                .map(|(i, b)| format!("(?P<__lp_term_{i}>{b})"))
                .collect::<Vec<_>>()
                .join("|");
            if let Ok(regex) = RegexBuilder::new(&combined)
                .case_insensitive(!case_sensitive)
                .size_limit(10 * 1024 * 1024)
                .build()
            {
                let mut group_indices = Vec::new();
                for i in 0..branches.len() {
                    let name = format!("__lp_term_{i}");
                    if let Some((idx, _)) = regex
                        .capture_names()
                        .enumerate()
                        .find(|(_, n)| *n == Some(name.as_str()))
                    {
                        group_indices.push(idx);
                    }
                }
                if group_indices.len() == branches.len() {
                    return Ok(Self {
                        regex,
                        terms: branches,
                        group_indices,
                    });
                }
            }
        }

        let regex = RegexBuilder::new(query)
            .case_insensitive(!case_sensitive)
            .size_limit(10 * 1024 * 1024)
            .build()
            .map_err(|e| format!("无效的正则表达式: {e}"))?;
        Ok(Self {
            regex,
            terms: vec![query.to_string()],
            group_indices: Vec::new(),
        })
    }

    fn count_hits(&self, line: &str) -> usize {
        self.regex
            .find_iter(line)
            .filter(|m| m.start() < m.end())
            .count()
    }

    fn find_utf16_spans(&self, line: &str) -> Vec<HighlightSpan> {
        let mut spans = Vec::new();
        let mut last_byte = 0usize;
        let mut utf16_pos = 0usize;

        if self.group_indices.len() <= 1 {
            for m in self.regex.find_iter(line) {
                if m.start() == m.end() {
                    continue;
                }
                utf16_pos += line[last_byte..m.start()].encode_utf16().count();
                let start_u16 = utf16_pos;
                let len_u16 = line[m.start()..m.end()].encode_utf16().count();
                utf16_pos += len_u16;
                last_byte = m.end();
                spans.push(HighlightSpan {
                    start: start_u16,
                    end: start_u16 + len_u16,
                    color_index: 0,
                });
            }
            return spans;
        }

        for caps in self.regex.captures_iter(line) {
            let Some(m) = caps.get(0) else {
                continue;
            };
            if m.start() == m.end() {
                continue;
            }
            let color_index = self
                .group_indices
                .iter()
                .enumerate()
                .find_map(|(term_idx, &group_idx)| {
                    caps.get(group_idx).map(|_| term_idx % COLOR_PALETTE_SIZE)
                })
                .unwrap_or(0);

            utf16_pos += line[last_byte..m.start()].encode_utf16().count();
            let start_u16 = utf16_pos;
            let len_u16 = line[m.start()..m.end()].encode_utf16().count();
            utf16_pos += len_u16;
            last_byte = m.end();
            spans.push(HighlightSpan {
                start: start_u16,
                end: start_u16 + len_u16,
                color_index,
            });
        }

        spans
    }
}

fn build_exclude_terms(raw: Option<&str>, case_sensitive: bool) -> Vec<String> {
    let Some(text) = raw else {
        return Vec::new();
    };
    text.split(|c| c == ',' || c == ';' || c == '|' || c == '\n')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            if case_sensitive {
                s.to_string()
            } else {
                s.to_lowercase()
            }
        })
        .collect()
}

fn is_excluded(line: &str, exclude_terms: &[String], case_sensitive: bool) -> bool {
    if exclude_terms.is_empty() {
        return false;
    }
    if case_sensitive {
        exclude_terms.iter().any(|t| line.contains(t.as_str()))
    } else {
        let lower = line.to_lowercase();
        exclude_terms.iter().any(|t| lower.contains(t.as_str()))
    }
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

struct CompiledSearch {
    matcher: Option<MultiTermMatcher>,
    level: Option<LogLevel>,
    exclude_terms: Vec<String>,
    time_start: Option<TimeBound>,
    time_end: Option<TimeBound>,
    case_sensitive: bool,
    cap: usize,
}

impl CompiledSearch {
    fn compile(query: &str, opts: &SearchFilterOptions) -> Result<Self, String> {
        let matcher = if query.trim().is_empty() {
            None
        } else {
            Some(MultiTermMatcher::build(
                query,
                opts.case_sensitive,
                opts.use_regex,
            )?)
        };
        let level = opts.level.as_deref().and_then(LogLevel::from_filter);
        let exclude_terms =
            build_exclude_terms(opts.exclude_query.as_deref(), opts.case_sensitive);
        let time_start = opts
            .time_start
            .as_deref()
            .map(|s| parse_time_bound(s, false))
            .transpose()?
            .flatten();
        let time_end = opts
            .time_end
            .as_deref()
            .map(|s| parse_time_bound(s, true))
            .transpose()?
            .flatten();

        if matcher.is_none()
            && level.is_none()
            && time_start.is_none()
            && time_end.is_none()
            && exclude_terms.is_empty()
        {
            return Err("请输入搜索关键字，或选择日志级别/时间范围进行筛选".to_string());
        }

        let cap = if opts.max_results == 0 {
            500
        } else {
            opts.max_results.clamp(1, 2000)
        };

        Ok(Self {
            matcher,
            level,
            exclude_terms,
            time_start,
            time_end,
            case_sensitive: opts.case_sensitive,
            cap,
        })
    }

    fn terms(&self) -> Vec<String> {
        self.matcher
            .as_ref()
            .map(|m| m.terms.clone())
            .unwrap_or_default()
    }

    fn match_hits_for_line(
        &self,
        line: &str,
        inherited_level: &mut Option<LogLevel>,
        inherited_ts: &mut Option<LineTimestamp>,
    ) -> usize {
        let detected_ts = LineTimestamp::detect(line);
        let is_header = detected_ts.is_some();
        if let Some(ts) = detected_ts {
            *inherited_ts = Some(ts);
            *inherited_level = LogLevel::detect_in_line(line);
        } else if let Some(lvl) = LogLevel::detect_in_line(line) {
            *inherited_level = Some(lvl);
        }

        if self.matcher.is_none() && !is_header {
            return 0;
        }

        if let Some(target_lvl) = self.level {
            if *inherited_level != Some(target_lvl) {
                return 0;
            }
        }

        if !matches_time_bounds(
            inherited_ts.as_ref(),
            self.time_start.as_ref(),
            self.time_end.as_ref(),
        ) {
            return 0;
        }

        if is_excluded(line, &self.exclude_terms, self.case_sensitive) {
            return 0;
        }

        match &self.matcher {
            Some(m) => m.count_hits(line),
            None => 1,
        }
    }

    fn evaluate_line(
        &self,
        line: &str,
        line_number: usize,
        inherited_level: &mut Option<LogLevel>,
        inherited_ts: &mut Option<LineTimestamp>,
        matches: &mut Vec<LogSearchMatch>,
        total_matches: &mut usize,
        matched_lines: &mut usize,
        truncated: &mut bool,
    ) {
        let hit_count = self.match_hits_for_line(line, inherited_level, inherited_ts);
        if hit_count > 0 {
            *total_matches += hit_count;
            *matched_lines += 1;
            if matches.len() < self.cap {
                let display = cap_display_line(line);
                let ranges = self
                    .matcher
                    .as_ref()
                    .map(|m| m.find_utf16_spans(&display))
                    .unwrap_or_default();
                matches.push(LogSearchMatch {
                    line_number,
                    content: display,
                    ranges,
                });
            } else {
                *truncated = true;
            }
        }
    }
}

pub fn search_log_file(
    path: &Path,
    query: &str,
    opts: &SearchFilterOptions,
) -> Result<LogSearchResult, String> {
    let compiled = CompiledSearch::compile(query, opts)?;
    let start = Instant::now();
    let file = File::open(path).map_err(|e| format!("无法打开日志文件: {e}"))?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut buf = Vec::with_capacity(1024);

    let mut line_number = 0usize;
    let mut total_matches = 0usize;
    let mut matched_lines = 0usize;
    let mut matches = Vec::new();
    let mut truncated = false;
    let mut inherited_level = None;
    let mut inherited_ts = None;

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
        compiled.evaluate_line(
            &line,
            line_number,
            &mut inherited_level,
            &mut inherited_ts,
            &mut matches,
            &mut total_matches,
            &mut matched_lines,
            &mut truncated,
        );
    }

    Ok(LogSearchResult {
        query: query.to_string(),
        terms: compiled.terms(),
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
    opts: &SearchFilterOptions,
) -> Result<LogSearchResult, String> {
    let compiled = CompiledSearch::compile(query, opts)?;
    let start = Instant::now();

    let mut total_matches = 0usize;
    let mut matched_lines = 0usize;
    let mut matches = Vec::new();
    let mut truncated = false;
    let mut inherited_level = None;
    let mut inherited_ts = None;

    for (idx, raw_line) in raw_text.lines().enumerate() {
        let line_number = idx + 1;
        let line = if line_number == 1 {
            raw_line.trim_start_matches('\u{FEFF}')
        } else {
            raw_line
        };
        compiled.evaluate_line(
            line,
            line_number,
            &mut inherited_level,
            &mut inherited_ts,
            &mut matches,
            &mut total_matches,
            &mut matched_lines,
            &mut truncated,
        );
    }

    Ok(LogSearchResult {
        query: query.to_string(),
        terms: compiled.terms(),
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
    let matcher = match query {
        Some(q) if !q.trim().is_empty() => {
            Some(MultiTermMatcher::build(q, case_sensitive, use_regex)?)
        }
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
        let ranges = matcher
            .as_ref()
            .map(|m| m.find_utf16_spans(&display))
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
    let matcher = match query {
        Some(q) if !q.trim().is_empty() => {
            Some(MultiTermMatcher::build(q, case_sensitive, use_regex)?)
        }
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
        let ranges = matcher
            .as_ref()
            .map(|m| m.find_utf16_spans(&display))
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

fn merge_line_intervals(matched_line_nums: &[usize], radius: usize) -> Vec<(usize, usize)> {
    let mut intervals: Vec<(usize, usize)> = Vec::new();
    for &ln in matched_line_nums {
        let start = ln.saturating_sub(radius).max(1);
        let end = ln.saturating_add(radius);
        if let Some(last) = intervals.last_mut() {
            if start <= last.1.saturating_add(1) {
                last.1 = last.1.max(end);
                continue;
            }
        }
        intervals.push((start, end));
    }
    intervals
}

pub fn export_filtered_log(
    file_path: Option<&Path>,
    raw_text: Option<&str>,
    query: &str,
    opts: &SearchFilterOptions,
    context_radius: usize,
    output_path: &Path,
) -> Result<ExportLogResult, String> {
    let compiled = CompiledSearch::compile(query, opts)?;
    let safe_radius = context_radius.min(50);

    // Pass 1: collect matched line numbers
    let mut matched_nums: Vec<usize> = Vec::new();
    let mut inherited_level = None;
    let mut inherited_ts = None;

    if let Some(path) = file_path {
        let file = File::open(path).map_err(|e| format!("无法打开日志文件: {e}"))?;
        let mut reader = BufReader::with_capacity(256 * 1024, file);
        let mut buf = Vec::with_capacity(1024);
        let mut line_number = 0usize;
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
            if compiled.match_hits_for_line(&line, &mut inherited_level, &mut inherited_ts) > 0 {
                matched_nums.push(line_number);
                if matched_nums.len() >= 10_000 {
                    break;
                }
            }
        }
    } else if let Some(text) = raw_text {
        for (idx, raw_line) in text.lines().enumerate() {
            let line_number = idx + 1;
            let line = if line_number == 1 {
                raw_line.trim_start_matches('\u{FEFF}')
            } else {
                raw_line
            };
            if compiled.match_hits_for_line(line, &mut inherited_level, &mut inherited_ts) > 0 {
                matched_nums.push(line_number);
                if matched_nums.len() >= 10_000 {
                    break;
                }
            }
        }
    } else {
        return Err("当前没有可导出的日志来源".to_string());
    }

    if matched_nums.is_empty() {
        return Err("当前筛选条件无命中行，未生成导出文件".to_string());
    }

    let intervals = merge_line_intervals(&matched_nums, safe_radius);
    let out_file =
        File::create(output_path).map_err(|e| format!("无法创建导出文件: {e}"))?;
    let mut writer = BufWriter::with_capacity(128 * 1024, out_file);

    writeln!(
        writer,
        "# LogPilot 精简日志导出 | 命中 {} 行 | 前后文半径 {} 行",
        matched_nums.len(),
        safe_radius
    )
    .map_err(|e| format!("写入导出文件失败: {e}"))?;

    let mut exported_lines = 0usize;
    let mut interval_idx = 0usize;
    let mut wrote_any_block = false;

    let mut process_export_line = |line_number: usize, line: &str| -> Result<bool, String> {
        while interval_idx < intervals.len() && line_number > intervals[interval_idx].1 {
            interval_idx += 1;
        }
        if interval_idx >= intervals.len() {
            return Ok(false); // Done with all intervals
        }
        let (start, end) = intervals[interval_idx];
        if line_number >= start && line_number <= end {
            if line_number == start {
                if wrote_any_block {
                    writeln!(writer).map_err(|e| format!("写入导出文件失败: {e}"))?;
                }
                if safe_radius > 0 {
                    writeln!(writer, "===== 第 {start} ~ {end} 行 =====")
                        .map_err(|e| format!("写入导出文件失败: {e}"))?;
                }
                wrote_any_block = true;
            }
            writeln!(writer, "[L{line_number}] {line}")
                .map_err(|e| format!("写入导出文件失败: {e}"))?;
            exported_lines += 1;
        }
        Ok(true)
    };

    if let Some(path) = file_path {
        let file = File::open(path).map_err(|e| format!("无法打开日志文件: {e}"))?;
        let mut reader = BufReader::with_capacity(256 * 1024, file);
        let mut buf = Vec::with_capacity(1024);
        let mut line_number = 0usize;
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
            if !process_export_line(line_number, &line)? {
                break;
            }
        }
    } else if let Some(text) = raw_text {
        for (idx, raw_line) in text.lines().enumerate() {
            let line_number = idx + 1;
            let line = if line_number == 1 {
                raw_line.trim_start_matches('\u{FEFF}')
            } else {
                raw_line
            };
            if !process_export_line(line_number, line)? {
                break;
            }
        }
    }

    writer
        .flush()
        .map_err(|e| format!("刷新导出文件失败: {e}"))?;
    drop(writer);

    let file_size_bytes = std::fs::metadata(output_path)
        .map(|m| m.len())
        .unwrap_or(0);

    Ok(ExportLogResult {
        output_path: output_path.to_string_lossy().into_owned(),
        exported_lines,
        matched_lines: matched_nums.len(),
        file_size_bytes,
    })
}

pub fn export_text_snippet(text: &str, output_path: &Path) -> Result<ExportLogResult, String> {
    if text.trim().is_empty() {
        return Err("导出内容为空".to_string());
    }
    let exported_lines = text.lines().count();
    std::fs::write(output_path, text).map_err(|e| format!("写入导出文件失败: {e}"))?;
    let file_size_bytes = std::fs::metadata(output_path)
        .map(|m| m.len())
        .unwrap_or(0);
    Ok(ExportLogResult {
        output_path: output_path.to_string_lossy().into_owned(),
        exported_lines,
        matched_lines: exported_lines,
        file_size_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;

    #[test]
    fn searches_chinese_keywords_with_exact_utf16_ranges() {
        let log = "\u{FEFF}2026-11-19 10:30:00 INFO 启动服务\r\n2026-11-19 10:33:37 ERROR 查询不到经济事项 [5956] 再次查询不到经济事项\r\n\tat com.bosssoft.Test.run(Test.java:10)\r\n";
        let res = search_raw_text(log, "查询不到经济事项", &SearchFilterOptions::default()).unwrap();
        assert_eq!(res.matched_lines, 1);
        assert_eq!(res.total_matches, 2);
        assert_eq!(res.matches[0].line_number, 2);
        assert_eq!(res.matches[0].ranges.len(), 2);

        let u16s: Vec<u16> = res.matches[0].content.encode_utf16().collect();
        let span = &res.matches[0].ranges[0];
        let matched_text = String::from_utf16(&u16s[span.start..span.end]).unwrap();
        assert_eq!(matched_text, "查询不到经济事项");
        assert_eq!(span.color_index, 0);
    }

    #[test]
    fn multi_keyword_assigns_distinct_color_indices() {
        let log = "2026-11-19 10:33:37 ERROR Feign 查询不到经济事项 [595628126]\n";
        let res = search_raw_text(
            log,
            "595628126|查询不到经济事项|Feign",
            &SearchFilterOptions::default(),
        )
        .unwrap();
        assert_eq!(res.terms, vec!["595628126", "查询不到经济事项", "Feign"]);
        assert_eq!(res.matches[0].ranges.len(), 3);
        assert_eq!(res.matches[0].ranges[0].color_index, 2); // Feign
        assert_eq!(res.matches[0].ranges[1].color_index, 1); // 查询不到经济事项
        assert_eq!(res.matches[0].ranges[2].color_index, 0); // 595628126
    }

    #[test]
    fn filters_by_level_exclude_and_time_window_with_multiline_inheritance() {
        let log = "\
[2026-11-19 10:25:00.100] [svc] [http-nio-1] [I] 查询不到经济事项 heartbeat
[2026-11-19 10:33:37.844] [svc] [http-nio-8] [TID: TR9988] [E] Feign调用异常
com.gov.chinatax.UnifiedFeignInvokeException: 查询不到经济事项 [5956]
[2026-11-19 10:33:38.100] [svc] [http-nio-9] [E] 查询不到经济事项 cache-skip
[2026-11-19 10:45:00.000] [svc] [http-nio-2] [E] 查询不到经济事项 late
";
        let opts = SearchFilterOptions {
            level: Some("ERROR".to_string()),
            exclude_query: Some("heartbeat, cache-skip".to_string()),
            time_start: Some("10:30".to_string()),
            time_end: Some("10:40".to_string()),
            ..Default::default()
        };
        let res = search_raw_text(log, "查询不到经济事项", &opts).unwrap();
        assert_eq!(res.matched_lines, 1);
        assert_eq!(res.matches[0].line_number, 3);
    }

    #[test]
    fn exports_filtered_log_with_merged_context_windows() {
        let tmp_in = env::temp_dir().join("log_pilot_export_in.log");
        let tmp_out = env::temp_dir().join("log_pilot_export_out.log");
        let log = (1..=12)
            .map(|i| {
                if i == 3 || i == 5 || i == 11 {
                    format!("2026-11-19 10:33:0{i} ERROR hit line {i}")
                } else {
                    format!("2026-11-19 10:33:0{i} INFO normal line {i}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(&tmp_in, &log).unwrap();

        let res = export_filtered_log(
            Some(&tmp_in),
            None,
            "hit line",
            &SearchFilterOptions::default(),
            1,
            &tmp_out,
        )
        .unwrap();

        assert_eq!(res.matched_lines, 3);
        // Intervals: [2..=4] merged with [4..=6] -> [2..=6] (5 lines), plus [10..=12] (3 lines) => 8 lines
        assert_eq!(res.exported_lines, 8);
        let written = fs::read_to_string(&tmp_out).unwrap();
        assert!(written.contains("[L3]"));
        assert!(written.contains("[L5]"));
        assert!(written.contains("[L11]"));
        assert!(!written.contains("[L8]"));

        let _ = fs::remove_file(&tmp_in);
        let _ = fs::remove_file(&tmp_out);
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
