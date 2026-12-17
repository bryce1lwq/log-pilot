use crate::log_source;
use crate::models::{
    ExportLogResult, FileLineTarget, HighlightSpan, LogContextLine, LogContextResult,
    LogSearchMatch, LogSearchResult, SearchGroundingMeta, TraceTimelineSummary,
};
use crate::sanitizer;
use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use regex::{Regex, RegexBuilder};
use std::borrow::Cow;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

const READ_BUF_SIZE: usize = 512 * 1024;
const HEADER_LEVEL_SCAN_LIMIT: usize = 320;
const MAX_DISPLAY_CHARS: usize = 4000;
const COLOR_PALETTE_SIZE: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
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
fn classify_level_token(token: &[u8]) -> Option<LogLevel> {
    if token.len() == 1 {
        return match token[0].to_ascii_uppercase() {
            b'E' | b'F' => Some(LogLevel::Error),
            b'W' => Some(LogLevel::Warn),
            b'I' => Some(LogLevel::Info),
            b'D' | b'T' => Some(LogLevel::Debug),
            _ => None,
        };
    }
    if token.eq_ignore_ascii_case(b"ERROR") || token.eq_ignore_ascii_case(b"FATAL") {
        Some(LogLevel::Error)
    } else if token.eq_ignore_ascii_case(b"WARN") || token.eq_ignore_ascii_case(b"WARNING") {
        Some(LogLevel::Warn)
    } else if token.eq_ignore_ascii_case(b"INFO") {
        Some(LogLevel::Info)
    } else if token.eq_ignore_ascii_case(b"DEBUG") || token.eq_ignore_ascii_case(b"TRACE") {
        Some(LogLevel::Debug)
    } else {
        None
    }
}

impl LogLevel {
    fn from_filter(raw: &str) -> Option<Self> {
        classify_level_token(raw.trim().as_bytes())
    }

    fn detect_bytes(line: &[u8]) -> Option<Self> {
        let limit = line.len().min(HEADER_LEVEL_SCAN_LIMIT);
        let scan = &line[..limit];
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

#[derive(Debug, Clone, Copy)]
struct LineTimestamp {
    date: Option<[u8; 10]>, // YYYY-MM-DD
    time: [u8; 8],          // HH:MM:SS
}

impl LineTimestamp {
    fn detect_bytes(line: &[u8]) -> Option<Self> {
        let s = if line.first() == Some(&b'[') {
            &line[1..]
        } else {
            line
        };

        // Full date + time: YYYY-MM-DD[T ]HH:MM:SS
        if s.len() >= 19
            && is_4_digits(&s[0..4])
            && s[4] == b'-'
            && is_2_digits(&s[5..7])
            && s[7] == b'-'
            && is_2_digits(&s[8..10])
            && (s[10] == b' ' || s[10] == b'T')
            && is_2_digits(&s[11..13])
            && s[13] == b':'
            && is_2_digits(&s[14..16])
            && s[16] == b':'
            && is_2_digits(&s[17..19])
        {
            let mut date = [0u8; 10];
            date.copy_from_slice(&s[0..10]);
            let mut time = [0u8; 8];
            time.copy_from_slice(&s[11..19]);
            return Some(Self {
                date: Some(date),
                time,
            });
        }

        // Time-only header: HH:MM:SS
        if s.len() >= 8
            && is_2_digits(&s[0..2])
            && s[2] == b':'
            && is_2_digits(&s[3..5])
            && s[5] == b':'
            && is_2_digits(&s[6..8])
        {
            let mut time = [0u8; 8];
            time.copy_from_slice(&s[0..8]);
            return Some(Self { date: None, time });
        }

        None
    }
}

#[derive(Debug, Clone, Copy)]
struct TimeBound {
    date: Option<[u8; 10]>,
    time: [u8; 8],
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
            let db = d.as_bytes();
            if db.len() != 10
                || !is_4_digits(&db[0..4])
                || db[4] != b'-'
                || !is_2_digits(&db[5..7])
                || db[7] != b'-'
                || !is_2_digits(&db[8..10])
            {
                return Err(format!(
                    "时间格式无效: {trimmed}（示例：10:30 或 2026-11-19 10:30:00）"
                ));
            }
            let mut date_arr = [0u8; 10];
            date_arr.copy_from_slice(db);
            (Some(date_arr), *t)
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

    let tb = formatted_time.as_bytes();
    if tb.len() != 8
        || !is_2_digits(&tb[0..2])
        || tb[2] != b':'
        || !is_2_digits(&tb[3..5])
        || tb[5] != b':'
        || !is_2_digits(&tb[6..8])
    {
        return Err(format!("时间格式无效: {trimmed}"));
    }

    let mut time_arr = [0u8; 8];
    time_arr.copy_from_slice(tb);

    Ok(Some(TimeBound {
        date: date_opt,
        time: time_arr,
    }))
}

pub fn validate_time_bound(raw: &str, is_end: bool) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let Some(bound) = parse_time_bound(trimmed, is_end)? else {
        return Ok(None);
    };
    let hh: u8 = std::str::from_utf8(&bound.time[0..2])
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(99);
    let mm: u8 = std::str::from_utf8(&bound.time[3..5])
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(99);
    let ss: u8 = std::str::from_utf8(&bound.time[6..8])
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(99);
    if hh > 23 || mm > 59 || ss > 59 {
        return Err(format!("时间超出合法范围: {trimmed}"));
    }
    if let Some(d) = bound.date {
        let mo: u8 = std::str::from_utf8(&d[5..7])
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(99);
        let da: u8 = std::str::from_utf8(&d[8..10])
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(99);
        if !(1..=12).contains(&mo) || !(1..=31).contains(&da) {
            return Err(format!("日期超出合法范围: {trimmed}"));
        }
    }
    Ok(Some(trimmed.replace('T', " ")))
}

#[inline]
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
        match (s.date, ts.date) {
            (Some(sd), Some(td)) => {
                if (td, ts.time) < (sd, s.time) {
                    return false;
                }
            }
            _ => {
                if ts.time < s.time {
                    return false;
                }
            }
        }
    }
    if let Some(e) = end {
        match (e.date, ts.date) {
            (Some(ed), Some(td)) => {
                if (td, ts.time) > (ed, e.time) {
                    return false;
                }
            }
            _ => {
                if ts.time > e.time {
                    return false;
                }
            }
        }
    }
    true
}

/// Checks whether ASCII case folding is exact for all characters in `terms`
/// (true for all ASCII letters/digits/punctuation and all caseless Unicode scripts such as CJK).
fn is_ascii_case_fold_exact(terms: &[String]) -> bool {
    terms.iter().all(|t| {
        t.chars()
            .all(|c| c.is_ascii() || (!c.is_uppercase() && !c.is_lowercase()))
    })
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

enum MatcherEngine {
    AhoCorasick {
        ac: AhoCorasick,
        or_clauses: Vec<Vec<usize>>,
        clause_masks: Option<Vec<u64>>,
    },
    Regex {
        regex: Regex,
        group_indices: Vec<usize>,
        and_term_regexes: Vec<Regex>,
        or_clauses: Vec<Vec<usize>>,
    },
}

struct MultiTermMatcher {
    engine: MatcherEngine,
    terms: Vec<String>,
}

/// Parses normal-mode query into deduplicated `terms` and DNF `or_clauses`.
/// Supports `|` (OR) and `&` / `&&` (same-line AND, tighter precedence than `|`). 916a5d6ffdbe4240baf05cde50e1b9f6.181.17967132307780695 & 经济事项 | Feign & timeout  等价于 (TraceId AND 经济事项) OR (Feign AND timeout)
fn parse_normal_query_dnf(query: &str) -> (Vec<String>, Vec<Vec<usize>>) {
    let mut terms: Vec<String> = Vec::new();
    let mut or_clauses: Vec<Vec<usize>> = Vec::new();

    for raw_branch in query.split('|') {
        let mut clause: Vec<usize> = Vec::new();
        for raw_part in raw_branch.split('&') {
            let trimmed = raw_part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let idx = if let Some(pos) = terms.iter().position(|t| t == trimmed) {
                pos
            } else {
                terms.push(trimmed.to_string());
                terms.len() - 1
            };
            if !clause.contains(&idx) {
                clause.push(idx);
            }
        }
        if !clause.is_empty() {
            or_clauses.push(clause);
        }
    }

    if terms.is_empty() {
        terms.push(query.to_string());
        or_clauses.push(vec![0]);
    }

    (terms, or_clauses)
}

impl MultiTermMatcher {
    fn build(query: &str, case_sensitive: bool, use_regex: bool) -> Result<Self, String> {
        if query.is_empty() {
            return Err("搜索关键字不能为空".to_string());
        }

        if !use_regex {
            let (terms, or_clauses) = parse_normal_query_dnf(query);
            let has_and = or_clauses.iter().any(|c| c.len() > 1);

            if case_sensitive || is_ascii_case_fold_exact(&terms) {
                let match_kind = if has_and {
                    MatchKind::Standard
                } else {
                    MatchKind::LeftmostFirst
                };
                let ac = AhoCorasickBuilder::new()
                    .ascii_case_insensitive(!case_sensitive)
                    .match_kind(match_kind)
                    .build(&terms)
                    .map_err(|e| format!("构造搜索匹配器失败: {e}"))?;
                let (effective_clauses, clause_masks) = if has_and {
                    let masks = if terms.len() <= 64 {
                        Some(
                            or_clauses
                                .iter()
                                .map(|c| c.iter().fold(0u64, |acc, &idx| acc | (1u64 << idx)))
                                .collect(),
                        )
                    } else {
                        None
                    };
                    (or_clauses, masks)
                } else {
                    (Vec::new(), None)
                };
                return Ok(Self {
                    engine: MatcherEngine::AhoCorasick {
                        ac,
                        or_clauses: effective_clauses,
                        clause_masks,
                    },
                    terms,
                });
            }

            let combined = terms
                .iter()
                .map(|t| format!("({})", regex::escape(t)))
                .collect::<Vec<_>>()
                .join("|");
            let regex = RegexBuilder::new(&combined)
                .case_insensitive(true)
                .size_limit(10 * 1024 * 1024)
                .build()
                .map_err(|e| format!("构造搜索匹配器失败: {e}"))?;
            let group_indices = (1..=terms.len()).collect();
            let (and_term_regexes, effective_clauses) = if has_and {
                let mut per_term = Vec::with_capacity(terms.len());
                for t in &terms {
                    let r = RegexBuilder::new(&regex::escape(t))
                        .case_insensitive(true)
                        .build()
                        .map_err(|e| format!("构造搜索匹配器失败: {e}"))?;
                    per_term.push(r);
                }
                (per_term, or_clauses)
            } else {
                (Vec::new(), Vec::new())
            };
            return Ok(Self {
                engine: MatcherEngine::Regex {
                    regex,
                    group_indices,
                    and_term_regexes,
                    or_clauses: effective_clauses,
                },
                terms,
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
                        engine: MatcherEngine::Regex {
                            regex,
                            group_indices,
                            and_term_regexes: Vec::new(),
                            or_clauses: Vec::new(),
                        },
                        terms: branches,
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
            engine: MatcherEngine::Regex {
                regex,
                group_indices: Vec::new(),
                and_term_regexes: Vec::new(),
                or_clauses: Vec::new(),
            },
            terms: vec![query.to_string()],
        })
    }

    #[inline]
    fn count_hits_bytes(&self, line: &[u8]) -> usize {
        match &self.engine {
            MatcherEngine::AhoCorasick {
                ac,
                or_clauses,
                clause_masks,
            } => {
                if or_clauses.is_empty() {
                    return ac.find_iter(line).count();
                }

                if let Some(masks) = clause_masks {
                    let mut seen_mask = 0u64;
                    let mut satisfied = false;
                    for m in ac.find_overlapping_iter(line) {
                        seen_mask |= 1u64 << m.pattern().as_usize();
                        if masks.iter().any(|&cm| (seen_mask & cm) == cm) {
                            satisfied = true;
                            break;
                        }
                    }
                    if !satisfied {
                        return 0;
                    }
                    return ac.find_iter(line).count().max(1);
                }

                let mut seen = vec![false; self.terms.len()];
                let mut found_any = false;
                for m in ac.find_overlapping_iter(line) {
                    found_any = true;
                    seen[m.pattern().as_usize()] = true;
                }
                if !found_any {
                    return 0;
                }
                if !or_clauses
                    .iter()
                    .any(|clause| clause.iter().all(|&idx| seen[idx]))
                {
                    return 0;
                }
                ac.find_iter(line).count().max(1)
            }
            MatcherEngine::Regex {
                regex,
                and_term_regexes,
                or_clauses,
                ..
            } => {
                let text = bytes_to_cow_str(line);
                if !or_clauses.is_empty() {
                    let satisfied = or_clauses
                        .iter()
                        .any(|clause| clause.iter().all(|&idx| and_term_regexes[idx].is_match(&text)));
                    if !satisfied {
                        return 0;
                    }
                }
                regex
                    .find_iter(&text)
                    .filter(|m| m.start() < m.end())
                    .count()
            }
        }
    }

    fn find_utf16_spans(&self, line: &str) -> Vec<HighlightSpan> {
        let mut spans = Vec::new();
        let mut last_byte = 0usize;
        let mut utf16_pos = 0usize;

        match &self.engine {
            MatcherEngine::AhoCorasick { ac, .. } => {
                let bytes = line.as_bytes();
                for m in ac.find_iter(bytes) {
                    if m.start() == m.end() {
                        continue;
                    }
                    // Ensure boundaries are valid UTF-8 char boundaries before slicing
                    if !line.is_char_boundary(m.start()) || !line.is_char_boundary(m.end()) {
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
                        color_index: m.pattern().as_usize() % COLOR_PALETTE_SIZE,
                    });
                }
                spans
            }
            MatcherEngine::Regex {
                regex,
                group_indices,
                ..
            } => {
                if group_indices.len() <= 1 {
                    for m in regex.find_iter(line) {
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

                for caps in regex.captures_iter(line) {
                    let Some(m) = caps.get(0) else {
                        continue;
                    };
                    if m.start() == m.end() {
                        continue;
                    }
                    let color_index = group_indices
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
    }
}

enum ExcludeMatcher {
    None,
    AhoCorasick(AhoCorasick),
    UnicodeLower(Vec<String>),
}

impl ExcludeMatcher {
    fn build(raw: Option<&str>, case_sensitive: bool) -> Result<Self, String> {
        let Some(text) = raw else {
            return Ok(Self::None);
        };
        let terms: Vec<String> = text
            .split(|c| c == ',' || c == ';' || c == '|' || c == '\n')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect();
        if terms.is_empty() {
            return Ok(Self::None);
        }
        if case_sensitive || is_ascii_case_fold_exact(&terms) {
            let ac = AhoCorasickBuilder::new()
                .ascii_case_insensitive(!case_sensitive)
                .build(&terms)
                .map_err(|e| format!("构造排除词匹配器失败: {e}"))?;
            Ok(Self::AhoCorasick(ac))
        } else {
            Ok(Self::UnicodeLower(
                terms.into_iter().map(|t| t.to_lowercase()).collect(),
            ))
        }
    }

    #[inline]
    fn is_empty(&self) -> bool {
        matches!(self, Self::None)
    }

    #[inline]
    fn is_excluded(&self, line: &[u8]) -> bool {
        match self {
            Self::None => false,
            Self::AhoCorasick(ac) => ac.is_match(line),
            Self::UnicodeLower(terms) => {
                let lower = bytes_to_cow_str(line).to_lowercase();
                terms.iter().any(|t| lower.contains(t.as_str()))
            }
        }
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
fn bytes_to_cow_str(bytes: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Ok(s) => Cow::Borrowed(s),
        Err(_) => String::from_utf8_lossy(bytes),
    }
}

fn cap_display_line(line: &str) -> String {
    if line.len() <= MAX_DISPLAY_CHARS || line.chars().count() <= MAX_DISPLAY_CHARS {
        return line.to_string();
    }
    let truncated: String = line.chars().take(MAX_DISPLAY_CHARS).collect();
    format!("{truncated}...")
}

/// Streams lines from a plain file or compressed/archived virtual locator in 512 KB chunks using SIMD `memchr`.
/// Callback receives `(1-based line_number, cleaned_line_bytes)` and returns `Ok(false)` to stop early.
fn stream_file_lines<F>(path: &Path, mut on_line: F) -> Result<(), String>
where
    F: FnMut(usize, &[u8]) -> Result<bool, String>,
{
    let locator = path.to_string_lossy();
    let ((), _) = log_source::with_log_reader(&locator, |reader, _meta| {
        let mut chunk = vec![0u8; READ_BUF_SIZE];
        let mut carry: Vec<u8> = Vec::with_capacity(4096);
        let mut line_number = 0usize;

        loop {
            let n = reader
                .read(&mut chunk)
                .map_err(|e| format!("读取日志文件失败: {e}"))?;
            if n == 0 {
                if !carry.is_empty() {
                    line_number += 1;
                    let clean = strip_line_ending_and_bom(&carry, line_number == 1);
                    let _ = on_line(line_number, clean)?;
                    carry.clear();
                }
                break;
            }

            let buf = &chunk[..n];
            let mut start = 0usize;

            for pos in memchr::memchr_iter(b'\n', buf) {
                line_number += 1;
                let keep_going = if !carry.is_empty() {
                    carry.extend_from_slice(&buf[start..=pos]);
                    let clean = strip_line_ending_and_bom(&carry, line_number == 1);
                    let res = on_line(line_number, clean)?;
                    carry.clear();
                    res
                } else {
                    let clean = strip_line_ending_and_bom(&buf[start..=pos], line_number == 1);
                    on_line(line_number, clean)?
                };
                start = pos + 1;
                if !keep_going {
                    return Ok(());
                }
            }

            if start < n {
                carry.extend_from_slice(&buf[start..n]);
            }
        }

        Ok(())
    })?;

    Ok(())
}

struct CompiledSearch {
    matcher: Option<MultiTermMatcher>,
    level: Option<LogLevel>,
    exclude: ExcludeMatcher,
    time_start: Option<TimeBound>,
    time_end: Option<TimeBound>,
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
        let exclude = ExcludeMatcher::build(opts.exclude_query.as_deref(), opts.case_sensitive)?;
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
            && exclude.is_empty()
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
            exclude,
            time_start,
            time_end,
            cap,
        })
    }

    fn terms(&self) -> Vec<String> {
        self.matcher
            .as_ref()
            .map(|m| m.terms.clone())
            .unwrap_or_default()
    }

    #[inline]
    fn match_hits_for_bytes(
        &self,
        line: &[u8],
        inherited_level: &mut Option<LogLevel>,
        inherited_ts: &mut Option<LineTimestamp>,
    ) -> usize {
        let needs_level = self.level.is_some();
        let needs_time = self.time_start.is_some() || self.time_end.is_some();
        let needs_header = self.matcher.is_none();

        let detected_ts = LineTimestamp::detect_bytes(line);
        let is_header = detected_ts.is_some();
        if let Some(ts) = detected_ts {
            *inherited_ts = Some(ts);
            if needs_level {
                *inherited_level = LogLevel::detect_bytes(line);
            }
        } else if needs_level {
            if let Some(lvl) = LogLevel::detect_bytes(line) {
                *inherited_level = Some(lvl);
            }
        }

        if needs_level || needs_time || needs_header {
            if needs_header && !is_header {
                return 0;
            }

            if let Some(target_lvl) = self.level {
                if *inherited_level != Some(target_lvl) {
                    return 0;
                }
            }

            if needs_time
                && !matches_time_bounds(
                    inherited_ts.as_ref(),
                    self.time_start.as_ref(),
                    self.time_end.as_ref(),
                )
            {
                return 0;
            }
        }

        let hits = match &self.matcher {
            Some(m) => {
                let count = m.count_hits_bytes(line);
                if count == 0 {
                    return 0;
                }
                count
            }
            None => 1,
        };

        if self.exclude.is_excluded(line) {
            return 0;
        }

        hits
    }

    #[inline]
    fn evaluate_line_bytes_with_cap(
        &self,
        line: &[u8],
        line_number: usize,
        file_path: Option<&str>,
        file_name: Option<&str>,
        collect_cap: usize,
        inherited_level: &mut Option<LogLevel>,
        inherited_ts: &mut Option<LineTimestamp>,
        matches: &mut Vec<LogSearchMatch>,
        total_matches: &mut usize,
        matched_lines: &mut usize,
        truncated: &mut bool,
    ) {
        let hit_count = self.match_hits_for_bytes(line, inherited_level, inherited_ts);
        if hit_count > 0 {
            *total_matches += hit_count;
            *matched_lines += 1;
            if matches.len() < collect_cap {
                let text = bytes_to_cow_str(line);
                let display = cap_display_line(&text);
                let ranges = self
                    .matcher
                    .as_ref()
                    .map(|m| m.find_utf16_spans(&display))
                    .unwrap_or_default();
                let timestamp = inherited_ts.as_ref().map(format_line_timestamp);
                matches.push(LogSearchMatch {
                    line_number,
                    content: display,
                    ranges,
                    file_path: file_path.map(ToString::to_string),
                    file_name: file_name.map(ToString::to_string),
                    timestamp,
                });
            } else {
                *truncated = true;
            }
        }
    }

    #[inline]
    fn evaluate_line_bytes(
        &self,
        line: &[u8],
        line_number: usize,
        file_path: Option<&str>,
        file_name: Option<&str>,
        inherited_level: &mut Option<LogLevel>,
        inherited_ts: &mut Option<LineTimestamp>,
        matches: &mut Vec<LogSearchMatch>,
        total_matches: &mut usize,
        matched_lines: &mut usize,
        truncated: &mut bool,
    ) {
        self.evaluate_line_bytes_with_cap(
            line,
            line_number,
            file_path,
            file_name,
            self.cap,
            inherited_level,
            inherited_ts,
            matches,
            total_matches,
            matched_lines,
            truncated,
        );
    }
}

fn file_display_name(path: &Path) -> String {
    log_source::display_name_from_locator(&path.to_string_lossy())
}

/// Water-filling fair quota allocation across multiple log slices so early high-volume slices
/// never starve subsequent slices when `total_collected > cap`.
fn compute_water_fill_quotas(counts: &[usize], cap: usize) -> Vec<usize> {
    let n = counts.len();
    let mut quotas = vec![0usize; n];
    let mut remaining = cap;

    while remaining > 0 {
        let active: Vec<usize> = (0..n).filter(|&i| quotas[i] < counts[i]).collect();
        if active.is_empty() {
            break;
        }
        let share = remaining / active.len();
        if share == 0 {
            for &i in active.iter().take(remaining) {
                quotas[i] += 1;
            }
            break;
        }
        let mut distributed = 0usize;
        for &i in &active {
            let give = share.min(counts[i] - quotas[i]);
            quotas[i] += give;
            distributed += give;
        }
        remaining = remaining.saturating_sub(distributed);
    }

    quotas
}

pub fn search_log_file(
    path: &Path,
    query: &str,
    opts: &SearchFilterOptions,
) -> Result<LogSearchResult, String> {
    let compiled = CompiledSearch::compile(query, opts)?;
    let start = Instant::now();

    let path_str = path.to_string_lossy().into_owned();
    let fname = file_display_name(path);

    let mut total_matches = 0usize;
    let mut matched_lines = 0usize;
    let mut matches = Vec::new();
    let mut truncated = false;
    let mut inherited_level = None;
    let mut inherited_ts = None;

    stream_file_lines(path, |line_number, line| {
        compiled.evaluate_line_bytes(
            line,
            line_number,
            Some(&path_str),
            Some(&fname),
            &mut inherited_level,
            &mut inherited_ts,
            &mut matches,
            &mut total_matches,
            &mut matched_lines,
            &mut truncated,
        );
        Ok(true)
    })?;

    Ok(LogSearchResult {
        query: query.to_string(),
        terms: compiled.terms(),
        total_matches,
        matched_lines,
        truncated,
        elapsed_ms: start.elapsed().as_millis(),
        matches,
        fair_quota_applied: false,
    })
}

pub fn search_log_files(
    file_paths: &[PathBuf],
    query: &str,
    opts: &SearchFilterOptions,
) -> Result<LogSearchResult, String> {
    if file_paths.is_empty() {
        return Err("请先导入日志文件后再搜索".to_string());
    }
    if file_paths.len() == 1 {
        return search_log_file(&file_paths[0], query, opts);
    }

    let compiled = CompiledSearch::compile(query, opts)?;
    let start = Instant::now();

    let mut total_matches = 0usize;
    let mut matched_lines = 0usize;
    let mut any_slice_truncated = false;

    let slice_count = file_paths.len();
    let per_slice_collect_cap = if slice_count <= 8 {
        compiled.cap
    } else {
        (compiled.cap / slice_count * 3)
            .max(80)
            .min(compiled.cap)
    };

    let mut per_slice_matches: Vec<Vec<LogSearchMatch>> = Vec::with_capacity(slice_count);

    for path in file_paths {
        let path_str = path.to_string_lossy().into_owned();
        let fname = file_display_name(path);
        let mut inherited_level = None;
        let mut inherited_ts = None;
        let mut slice_matches = Vec::new();
        let mut slice_truncated = false;

        stream_file_lines(path, |line_number, line| {
            compiled.evaluate_line_bytes_with_cap(
                line,
                line_number,
                Some(&path_str),
                Some(&fname),
                per_slice_collect_cap,
                &mut inherited_level,
                &mut inherited_ts,
                &mut slice_matches,
                &mut total_matches,
                &mut matched_lines,
                &mut slice_truncated,
            );
            Ok(true)
        })?;

        if slice_truncated {
            any_slice_truncated = true;
        }
        per_slice_matches.push(slice_matches);
    }

    let total_collected: usize = per_slice_matches.iter().map(Vec::len).sum();
    let non_empty_slices = per_slice_matches.iter().filter(|v| !v.is_empty()).count();
    let (matches, truncated, fair_quota_applied) = if total_collected <= compiled.cap {
        let mut combined = Vec::with_capacity(total_collected);
        for mut bucket in per_slice_matches {
            combined.append(&mut bucket);
        }
        let trunc = any_slice_truncated || matched_lines > combined.len();
        (combined, trunc, trunc && non_empty_slices > 1)
    } else {
        let counts: Vec<usize> = per_slice_matches.iter().map(Vec::len).collect();
        let quotas = compute_water_fill_quotas(&counts, compiled.cap);
        let mut combined = Vec::with_capacity(compiled.cap);
        for (mut bucket, quota) in per_slice_matches.into_iter().zip(quotas.into_iter()) {
            bucket.truncate(quota);
            combined.append(&mut bucket);
        }
        (combined, true, non_empty_slices > 1)
    };

    Ok(LogSearchResult {
        query: query.to_string(),
        terms: compiled.terms(),
        total_matches,
        matched_lines,
        truncated,
        elapsed_ms: start.elapsed().as_millis(),
        matches,
        fair_quota_applied,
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
        let line = strip_line_ending_and_bom(raw_line.as_bytes(), line_number == 1);
        compiled.evaluate_line_bytes(
            line,
            line_number,
            None,
            None,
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
        fair_quota_applied: false,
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

    let locator = path.to_string_lossy();
    let (result, _) = log_source::with_log_reader(&locator, |reader, _meta| {
        let mut chunk = vec![0u8; READ_BUF_SIZE];
        let mut carry: Vec<u8> = Vec::new();

        let mut completed_lines = 0usize;
        let mut lines = Vec::with_capacity(end_line.saturating_sub(start_line).saturating_add(1));
        let mut has_more_after = false;

        let mut push_context_line = |line_number: usize, raw: &[u8]| {
            let clean = strip_line_ending_and_bom(raw, line_number == 1);
            let text = bytes_to_cow_str(clean);
            let display = cap_display_line(&text);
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
        };

        'outer: loop {
            let n = reader
                .read(&mut chunk)
                .map_err(|e| format!("读取日志上下文失败: {e}"))?;
            if n == 0 {
                if !carry.is_empty() {
                    completed_lines += 1;
                    if completed_lines >= start_line && completed_lines <= end_line {
                        push_context_line(completed_lines, &carry);
                    } else if completed_lines > end_line {
                        has_more_after = true;
                    }
                    carry.clear();
                }
                break;
            }

            if completed_lines >= end_line {
                completed_lines += 1;
                has_more_after = true;
                break;
            }

            let buf = &chunk[..n];
            let mut start = 0usize;

            // Fast SIMD skip before reaching `start_line` (zero copy, zero allocation)
            if completed_lines + 1 < start_line {
                let mut reached_window = false;
                for pos in memchr::memchr_iter(b'\n', buf) {
                    completed_lines += 1;
                    if completed_lines + 1 >= start_line {
                        start = pos + 1;
                        reached_window = true;
                        break;
                    }
                }
                if !reached_window {
                    continue;
                }
            }

            // Collect lines within [start_line..=end_line]
            let window_start = start;
            for rel_pos in memchr::memchr_iter(b'\n', &buf[window_start..]) {
                let abs_pos = window_start + rel_pos;
                completed_lines += 1;
                if completed_lines > end_line {
                    has_more_after = true;
                    break 'outer;
                }
                if !carry.is_empty() {
                    carry.extend_from_slice(&buf[start..=abs_pos]);
                    push_context_line(completed_lines, &carry);
                    carry.clear();
                } else {
                    push_context_line(completed_lines, &buf[start..=abs_pos]);
                }
                start = abs_pos + 1;
            }

            if start < n {
                if completed_lines >= end_line {
                    completed_lines += 1;
                    has_more_after = true;
                    break;
                }
                carry.extend_from_slice(&buf[start..n]);
            }
        }

        let actual_start = lines.first().map(|l| l.line_number).unwrap_or(start_line);
        let actual_end = lines.last().map(|l| l.line_number).unwrap_or(actual_start);

        Ok(LogContextResult {
            target_line: safe_target,
            start_line: actual_start,
            end_line: actual_end,
            total_lines: completed_lines,
            has_more_before: actual_start > 1,
            has_more_after,
            lines,
        })
    })?;

    Ok(result)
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

pub fn load_lines_by_numbers(
    file_path: Option<&Path>,
    raw_text: Option<&str>,
    line_numbers: &[usize],
    highlight_query: Option<&str>,
    total_count: Option<usize>,
) -> Result<LogSearchResult, String> {
    let start = Instant::now();
    let mut targets: Vec<usize> = line_numbers.iter().copied().filter(|&n| n > 0).collect();
    targets.sort_unstable();
    targets.dedup();

    let matcher = highlight_query
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .and_then(|q| MultiTermMatcher::build(q, false, false).ok());

    let query_str = highlight_query
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let terms = matcher
        .as_ref()
        .map(|m| m.terms.clone())
        .unwrap_or_default();

    if targets.is_empty() {
        return Ok(LogSearchResult {
            query: query_str,
            terms,
            total_matches: total_count.unwrap_or(0),
            matched_lines: total_count.unwrap_or(0),
            truncated: false,
            elapsed_ms: start.elapsed().as_millis(),
            matches: Vec::new(),
            fair_quota_applied: false,
        });
    }

    let mut matches = Vec::with_capacity(targets.len());
    let mut cursor = 0usize;
    let path_str_opt = file_path.map(|p| p.to_string_lossy().into_owned());
    let file_name_opt = file_path.map(file_display_name);

    let mut collect_line = |line_number: usize, line_bytes: &[u8]| -> Result<bool, String> {
        while cursor < targets.len() && targets[cursor] < line_number {
            cursor += 1;
        }
        if cursor >= targets.len() {
            return Ok(false);
        }
        if line_number == targets[cursor] {
            let text = bytes_to_cow_str(line_bytes);
            let display = cap_display_line(&text);
            let ranges = matcher
                .as_ref()
                .map(|m| m.find_utf16_spans(&display))
                .unwrap_or_default();
            let timestamp = LineTimestamp::detect_bytes(line_bytes).map(|ts| format_line_timestamp(&ts));
            matches.push(LogSearchMatch {
                line_number,
                content: display,
                ranges,
                file_path: path_str_opt.clone(),
                file_name: file_name_opt.clone(),
                timestamp,
            });
            cursor += 1;
            if cursor >= targets.len() {
                return Ok(false);
            }
        }
        Ok(true)
    };

    if let Some(path) = file_path {
        stream_file_lines(path, |line_number, line| collect_line(line_number, line))?;
    } else if let Some(text) = raw_text {
        for (idx, raw_line) in text.lines().enumerate() {
            let line_number = idx + 1;
            let line = strip_line_ending_and_bom(raw_line.as_bytes(), line_number == 1);
            if !collect_line(line_number, line)? {
                break;
            }
        }
    } else {
        return Err("当前没有可读取的日志来源".to_string());
    }

    let loaded = matches.len();
    let reported_total = total_count.unwrap_or(loaded).max(loaded);
    Ok(LogSearchResult {
        query: query_str,
        terms,
        total_matches: reported_total,
        matched_lines: reported_total,
        truncated: reported_total > loaded,
        elapsed_ms: start.elapsed().as_millis(),
        matches,
        fair_quota_applied: false,
    })
}

pub fn load_lines_by_file_targets(
    file_targets: &[FileLineTarget],
    highlight_query: Option<&str>,
    total_count: Option<usize>,
) -> Result<LogSearchResult, String> {
    let start = Instant::now();
    let matcher = highlight_query
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .and_then(|q| MultiTermMatcher::build(q, false, false).ok());

    let query_str = highlight_query
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let terms = matcher
        .as_ref()
        .map(|m| m.terms.clone())
        .unwrap_or_default();

    let mut matches = Vec::new();
    const MAX_COMBINED_LINES: usize = 1000;

    for ft in file_targets {
        if matches.len() >= MAX_COMBINED_LINES {
            break;
        }
        if ft.file_path.trim().is_empty() {
            continue;
        }
        let mut targets: Vec<usize> = ft.line_numbers.iter().copied().filter(|&n| n > 0).collect();
        targets.sort_unstable();
        targets.dedup();
        if targets.is_empty() {
            continue;
        }
        let path = PathBuf::from(&ft.file_path);
        let path_str = path.to_string_lossy().into_owned();
        let fname = file_display_name(&path);
        let mut cursor = 0usize;

        stream_file_lines(&path, |line_number, line_bytes| {
            while cursor < targets.len() && targets[cursor] < line_number {
                cursor += 1;
            }
            if cursor >= targets.len() || matches.len() >= MAX_COMBINED_LINES {
                return Ok(false);
            }
            if line_number == targets[cursor] {
                let text = bytes_to_cow_str(line_bytes);
                let display = cap_display_line(&text);
                let ranges = matcher
                    .as_ref()
                    .map(|m| m.find_utf16_spans(&display))
                    .unwrap_or_default();
                let timestamp = LineTimestamp::detect_bytes(line_bytes)
                    .map(|ts| format_line_timestamp(&ts));
                matches.push(LogSearchMatch {
                    line_number,
                    content: display,
                    ranges,
                    file_path: Some(path_str.clone()),
                    file_name: Some(fname.clone()),
                    timestamp,
                });
                cursor += 1;
                if cursor >= targets.len() || matches.len() >= MAX_COMBINED_LINES {
                    return Ok(false);
                }
            }
            Ok(true)
        })?;
    }

    let loaded = matches.len();
    let reported_total = total_count.unwrap_or(loaded).max(loaded);
    Ok(LogSearchResult {
        query: query_str,
        terms,
        total_matches: reported_total,
        matched_lines: reported_total,
        truncated: reported_total > loaded,
        elapsed_ms: start.elapsed().as_millis(),
        matches,
        fair_quota_applied: false,
    })
}

fn write_intervals_export(
    file_path: Option<&Path>,
    raw_text: Option<&str>,
    matched_nums: &[usize],
    safe_radius: usize,
    output_path: &Path,
) -> Result<ExportLogResult, String> {
    let intervals = merge_line_intervals(matched_nums, safe_radius);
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

    let mut process_export_line = |line_number: usize, line_bytes: &[u8]| -> Result<bool, String> {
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
            let text = bytes_to_cow_str(line_bytes);
            writeln!(writer, "[L{line_number}] {text}")
                .map_err(|e| format!("写入导出文件失败: {e}"))?;
            exported_lines += 1;
        }
        Ok(true)
    };

    if let Some(path) = file_path {
        stream_file_lines(path, |line_number, line| {
            process_export_line(line_number, line)
        })?;
    } else if let Some(text) = raw_text {
        for (idx, raw_line) in text.lines().enumerate() {
            let line_number = idx + 1;
            let line = strip_line_ending_and_bom(raw_line.as_bytes(), line_number == 1);
            if !process_export_line(line_number, line)? {
                break;
            }
        }
    } else {
        return Err("当前没有可导出的日志来源".to_string());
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

pub fn export_lines_by_numbers(
    file_path: Option<&Path>,
    raw_text: Option<&str>,
    line_numbers: &[usize],
    context_radius: usize,
    output_path: &Path,
) -> Result<ExportLogResult, String> {
    let mut matched_nums: Vec<usize> = line_numbers.iter().copied().filter(|&n| n > 0).collect();
    matched_nums.sort_unstable();
    matched_nums.dedup();
    if matched_nums.is_empty() {
        return Err("当前异常聚类无有效行号可导出".to_string());
    }
    let safe_radius = context_radius.min(50);
    write_intervals_export(file_path, raw_text, &matched_nums, safe_radius, output_path)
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
        stream_file_lines(path, |line_number, line| {
            if compiled.match_hits_for_bytes(line, &mut inherited_level, &mut inherited_ts) > 0 {
                matched_nums.push(line_number);
                if matched_nums.len() >= 10_000 {
                    return Ok(false);
                }
            }
            Ok(true)
        })?;
    } else if let Some(text) = raw_text {
        for (idx, raw_line) in text.lines().enumerate() {
            let line_number = idx + 1;
            let line = strip_line_ending_and_bom(raw_line.as_bytes(), line_number == 1);
            if compiled.match_hits_for_bytes(line, &mut inherited_level, &mut inherited_ts) > 0 {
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

    write_intervals_export(file_path, raw_text, &matched_nums, safe_radius, output_path)
}

fn write_multi_file_intervals_export(
    per_file_matches: &[(PathBuf, Vec<usize>)],
    safe_radius: usize,
    output_path: &Path,
) -> Result<ExportLogResult, String> {
    let total_matched: usize = per_file_matches.iter().map(|(_, nums)| nums.len()).sum();
    let hit_files = per_file_matches
        .iter()
        .filter(|(_, nums)| !nums.is_empty())
        .count();
    if total_matched == 0 {
        return Err("当前筛选条件无命中行，未生成导出文件".to_string());
    }

    let out_file =
        File::create(output_path).map_err(|e| format!("无法创建导出文件: {e}"))?;
    let mut writer = BufWriter::with_capacity(128 * 1024, out_file);

    writeln!(
        writer,
        "# LogPilot 精简日志导出 | 涉及 {} 个文件 | 命中 {} 行 | 前后文半径 {} 行",
        hit_files, total_matched, safe_radius
    )
    .map_err(|e| format!("写入导出文件失败: {e}"))?;

    let mut exported_lines = 0usize;
    let mut wrote_any_file = false;

    for (path, matched_nums) in per_file_matches {
        if matched_nums.is_empty() {
            continue;
        }
        let intervals = merge_line_intervals(matched_nums, safe_radius);
        let fname = file_display_name(path);
        if wrote_any_file {
            writeln!(writer).map_err(|e| format!("写入导出文件失败: {e}"))?;
        }
        writeln!(
            writer,
            "================ {}（命中 {} 行）================",
            fname,
            matched_nums.len()
        )
        .map_err(|e| format!("写入导出文件失败: {e}"))?;
        wrote_any_file = true;

        let mut interval_idx = 0usize;
        let mut wrote_any_block = false;

        stream_file_lines(path, |line_number, line_bytes| {
            while interval_idx < intervals.len() && line_number > intervals[interval_idx].1 {
                interval_idx += 1;
            }
            if interval_idx >= intervals.len() {
                return Ok(false);
            }
            let (start, end) = intervals[interval_idx];
            if line_number >= start && line_number <= end {
                if line_number == start {
                    if wrote_any_block {
                        writeln!(writer).map_err(|e| format!("写入导出文件失败: {e}"))?;
                    }
                    if safe_radius > 0 {
                        writeln!(writer, "===== {fname} 第 {start} ~ {end} 行 =====")
                            .map_err(|e| format!("写入导出文件失败: {e}"))?;
                    }
                    wrote_any_block = true;
                }
                let text = bytes_to_cow_str(line_bytes);
                writeln!(writer, "[L{line_number}] {text}")
                    .map_err(|e| format!("写入导出文件失败: {e}"))?;
                exported_lines += 1;
            }
            Ok(true)
        })?;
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
        matched_lines: total_matched,
        file_size_bytes,
    })
}

pub fn export_lines_by_file_targets(
    file_targets: &[FileLineTarget],
    context_radius: usize,
    output_path: &Path,
) -> Result<ExportLogResult, String> {
    let mut per_file: Vec<(PathBuf, Vec<usize>)> = Vec::new();
    for ft in file_targets {
        if ft.file_path.trim().is_empty() {
            continue;
        }
        let mut nums: Vec<usize> = ft.line_numbers.iter().copied().filter(|&n| n > 0).collect();
        nums.sort_unstable();
        nums.dedup();
        if !nums.is_empty() {
            per_file.push((PathBuf::from(&ft.file_path), nums));
        }
    }
    if per_file.is_empty() {
        return Err("当前异常聚类无有效行号可导出".to_string());
    }
    let safe_radius = context_radius.min(50);
    write_multi_file_intervals_export(&per_file, safe_radius, output_path)
}

pub fn export_filtered_logs_multi(
    file_paths: &[PathBuf],
    query: &str,
    opts: &SearchFilterOptions,
    context_radius: usize,
    output_path: &Path,
) -> Result<ExportLogResult, String> {
    if file_paths.is_empty() {
        return Err("当前没有可导出的日志来源".to_string());
    }
    if file_paths.len() == 1 {
        return export_filtered_log(
            Some(&file_paths[0]),
            None,
            query,
            opts,
            context_radius,
            output_path,
        );
    }

    let compiled = CompiledSearch::compile(query, opts)?;
    let safe_radius = context_radius.min(50);
    let mut per_file: Vec<(PathBuf, Vec<usize>)> = Vec::new();
    let mut total_collected = 0usize;

    for path in file_paths {
        if total_collected >= 10_000 {
            break;
        }
        let mut matched_nums: Vec<usize> = Vec::new();
        let mut inherited_level = None;
        let mut inherited_ts = None;
        stream_file_lines(path, |line_number, line| {
            if compiled.match_hits_for_bytes(line, &mut inherited_level, &mut inherited_ts) > 0 {
                matched_nums.push(line_number);
                total_collected += 1;
                if total_collected >= 10_000 {
                    return Ok(false);
                }
            }
            Ok(true)
        })?;
        if !matched_nums.is_empty() {
            per_file.push((path.clone(), matched_nums));
        }
    }

    if per_file.is_empty() {
        return Err("当前筛选条件无命中行，未生成导出文件".to_string());
    }

    write_multi_file_intervals_export(&per_file, safe_radius, output_path)
}

fn format_line_timestamp(ts: &LineTimestamp) -> String {
    let time_str = std::str::from_utf8(&ts.time).unwrap_or("");
    if let Some(date) = &ts.date {
        let date_str = std::str::from_utf8(date).unwrap_or("");
        format!("{date_str} {time_str}")
    } else {
        time_str.to_string()
    }
}

fn truncate_trace_line(line: &str, max_chars: usize) -> String {
    if line.len() <= max_chars || line.chars().count() <= max_chars {
        return line.to_string();
    }
    let truncated: String = line.chars().take(max_chars).collect();
    format!("{truncated}...(已裁剪)")
}

pub fn extract_trace_timeline(
    file_path: Option<&Path>,
    raw_text: Option<&str>,
    trace_id: &str,
) -> Result<TraceTimelineSummary, String> {
    const MAX_TRACE_EVENTS: usize = 60;
    const MAX_CONT_LINES_PER_EVENT: usize = 24;
    const MAX_LINE_CHARS: usize = 480;
    const MAX_TOTAL_CHARS: usize = 16_000;

    let trimmed_id = trace_id.trim();
    if trimmed_id.is_empty() {
        return Err("TraceId 不能为空".to_string());
    }

    let matcher = AhoCorasickBuilder::new()
        .ascii_case_insensitive(true)
        .build([trimmed_id])
        .map_err(|e| format!("构造 TraceId 匹配器失败: {e}"))?;

    let mut total_events = 0usize;
    let mut error_events = 0usize;
    let mut warn_events = 0usize;
    let mut first_timestamp = String::new();
    let mut last_timestamp = String::new();
    let mut first_error_line: Option<usize> = None;
    let mut truncated = false;

    let mut collected_events = 0usize;
    let mut in_target_trace = false;
    let mut current_event_capturing = false;
    let mut current_cont_lines = 0usize;
    let mut timeline_buf = String::new();
    let mut total_chars = 0usize;

    let mut append_line = |line_number: usize, text: &str, truncated_flag: &mut bool| {
        if total_chars >= MAX_TOTAL_CHARS {
            *truncated_flag = true;
            return;
        }
        let clipped = truncate_trace_line(text, MAX_LINE_CHARS);
        let entry = format!("[L{line_number}] {clipped}\n");
        let entry_chars = entry.chars().count();
        if total_chars + entry_chars > MAX_TOTAL_CHARS {
            *truncated_flag = true;
            return;
        }
        timeline_buf.push_str(&entry);
        total_chars += entry_chars;
    };

    let mut process_line = |line_number: usize, line: &[u8]| -> Result<bool, String> {
        let detected_ts = LineTimestamp::detect_bytes(line);
        if let Some(ts) = detected_ts {
            if matcher.is_match(line) {
                total_events += 1;
                in_target_trace = true;
                current_cont_lines = 0;

                let ts_str = format_line_timestamp(&ts);
                if first_timestamp.is_empty() {
                    first_timestamp = ts_str.clone();
                }
                last_timestamp = ts_str;

                let lvl = LogLevel::detect_bytes(line);
                if matches!(lvl, Some(LogLevel::Error)) {
                    error_events += 1;
                    if first_error_line.is_none() {
                        first_error_line = Some(line_number);
                    }
                } else if matches!(lvl, Some(LogLevel::Warn)) {
                    warn_events += 1;
                }

                if collected_events < MAX_TRACE_EVENTS {
                    collected_events += 1;
                    current_event_capturing = true;
                    let text = bytes_to_cow_str(line);
                    append_line(line_number, &text, &mut truncated);
                } else {
                    current_event_capturing = false;
                    truncated = true;
                }
            } else {
                in_target_trace = false;
                current_event_capturing = false;
            }
            return Ok(true);
        }

        // Continuation line (stack frames, Caused by, multi-line SQL/JSON)
        if in_target_trace {
            if first_error_line.is_none()
                && (line.windows(9).any(|w| w == b"Exception")
                    || line.starts_with(b"Caused by:"))
            {
                first_error_line = Some(line_number);
            }
            if current_event_capturing {
                if current_cont_lines < MAX_CONT_LINES_PER_EVENT {
                    current_cont_lines += 1;
                    let text = bytes_to_cow_str(line);
                    append_line(line_number, &text, &mut truncated);
                } else {
                    truncated = true;
                }
            }
            return Ok(true);
        }

        // Non-header standalone line directly containing the TraceId (e.g. pasted snippets)
        if matcher.is_match(line) {
            total_events += 1;
            in_target_trace = true;
            current_cont_lines = 0;
            let lvl = LogLevel::detect_bytes(line);
            if matches!(lvl, Some(LogLevel::Error)) {
                error_events += 1;
                if first_error_line.is_none() {
                    first_error_line = Some(line_number);
                }
            } else if matches!(lvl, Some(LogLevel::Warn)) {
                warn_events += 1;
            }
            if collected_events < MAX_TRACE_EVENTS {
                collected_events += 1;
                current_event_capturing = true;
                let text = bytes_to_cow_str(line);
                append_line(line_number, &text, &mut truncated);
            } else {
                current_event_capturing = false;
                truncated = true;
            }
        }

        Ok(true)
    };

    if let Some(path) = file_path {
        stream_file_lines(path, |line_number, line| process_line(line_number, line))?;
    } else if let Some(text) = raw_text {
        for (idx, raw_line) in text.lines().enumerate() {
            let line_number = idx + 1;
            let line = strip_line_ending_and_bom(raw_line.as_bytes(), line_number == 1);
            if !process_line(line_number, line)? {
                break;
            }
        }
    } else {
        return Err("当前没有可读取的日志来源".to_string());
    }

    if total_events == 0 {
        return Err(format!(
            "未在当前日志中找到与 TraceId「{trimmed_id}」相关的记录"
        ));
    }

    let sanitized = sanitizer::sanitize_text(timeline_buf.trim_end());
    let involved_files = file_path
        .map(|p| vec![file_display_name(p)])
        .unwrap_or_default();
    let first_error_file_path = first_error_line
        .and_then(|_| file_path.map(|p| p.to_string_lossy().into_owned()));
    Ok(TraceTimelineSummary {
        trace_id: trimmed_id.to_string(),
        total_events,
        error_events,
        warn_events,
        first_timestamp: if first_timestamp.is_empty() {
            "未知".to_string()
        } else {
            first_timestamp
        },
        last_timestamp: if last_timestamp.is_empty() {
            "未知".to_string()
        } else {
            last_timestamp
        },
        first_error_line,
        first_error_file_path,
        involved_files,
        sanitized_hits: sanitized.total_hits,
        truncated,
        timeline_preview: sanitized.sanitized_text,
    })
}

struct TraceEventEntry {
    sort_ts: String,
    display_ts: String,
    file_order: usize,
    file_name: String,
    file_path: String,
    line_number: usize,
    is_error: bool,
    is_warn: bool,
    lines: Vec<(usize, String)>,
}

pub fn extract_trace_timeline_multi(
    file_paths: &[PathBuf],
    raw_text: Option<&str>,
    trace_id: &str,
) -> Result<TraceTimelineSummary, String> {
    if file_paths.is_empty() {
        return extract_trace_timeline(None, raw_text, trace_id);
    }
    if file_paths.len() == 1 {
        return extract_trace_timeline(Some(&file_paths[0]), None, trace_id);
    }

    const MAX_EVENTS_PER_FILE: usize = 80;
    const MAX_TOTAL_EVENTS: usize = 80;
    const MAX_CONT_LINES_PER_EVENT: usize = 20;
    const MAX_LINE_CHARS: usize = 460;
    const MAX_TOTAL_CHARS: usize = 16_000;

    let trimmed_id = trace_id.trim();
    if trimmed_id.is_empty() {
        return Err("TraceId 不能为空".to_string());
    }

    let matcher = AhoCorasickBuilder::new()
        .ascii_case_insensitive(true)
        .build([trimmed_id])
        .map_err(|e| format!("构造 TraceId 匹配器失败: {e}"))?;

    let mut total_events = 0usize;
    let mut error_events = 0usize;
    let mut warn_events = 0usize;
    let mut truncated = false;
    let mut involved_files: Vec<String> = Vec::new();
    let mut all_events: Vec<TraceEventEntry> = Vec::new();

    for (file_order, path) in file_paths.iter().enumerate() {
        let fname = file_display_name(path);
        let fpath_str = path.to_string_lossy().into_owned();
        let mut file_events: Vec<TraceEventEntry> = Vec::new();
        let mut in_target = false;
        let mut capturing = false;
        let mut cont_count = 0usize;
        let mut file_hit = false;

        stream_file_lines(path, |line_number, line| {
            let detected_ts = LineTimestamp::detect_bytes(line);
            if let Some(ts) = detected_ts {
                if matcher.is_match(line) {
                    total_events += 1;
                    file_hit = true;
                    in_target = true;
                    cont_count = 0;

                    let ts_str = format_line_timestamp(&ts);
                    let lvl = LogLevel::detect_bytes(line);
                    let is_err = matches!(lvl, Some(LogLevel::Error));
                    let is_warn = matches!(lvl, Some(LogLevel::Warn));
                    if is_err {
                        error_events += 1;
                    } else if is_warn {
                        warn_events += 1;
                    }

                    if file_events.len() < MAX_EVENTS_PER_FILE {
                        capturing = true;
                        let text = truncate_trace_line(&bytes_to_cow_str(line), MAX_LINE_CHARS);
                        file_events.push(TraceEventEntry {
                            sort_ts: ts_str.clone(),
                            display_ts: ts_str,
                            file_order,
                            file_name: fname.clone(),
                            file_path: fpath_str.clone(),
                            line_number,
                            is_error: is_err,
                            is_warn,
                            lines: vec![(line_number, text)],
                        });
                    } else {
                        capturing = false;
                        truncated = true;
                    }
                } else {
                    in_target = false;
                    capturing = false;
                }
                return Ok(true);
            }

            if in_target {
                let looks_exc = line.windows(9).any(|w| w == b"Exception")
                    || line.starts_with(b"Caused by:");
                if let Some(last_ev) = file_events.last_mut() {
                    if looks_exc {
                        last_ev.is_error = true;
                    }
                    if capturing {
                        if cont_count < MAX_CONT_LINES_PER_EVENT {
                            cont_count += 1;
                            let text =
                                truncate_trace_line(&bytes_to_cow_str(line), MAX_LINE_CHARS);
                            last_ev.lines.push((line_number, text));
                        } else {
                            truncated = true;
                        }
                    }
                }
                return Ok(true);
            }

            if matcher.is_match(line) {
                total_events += 1;
                file_hit = true;
                in_target = true;
                cont_count = 0;
                let lvl = LogLevel::detect_bytes(line);
                let is_err = matches!(lvl, Some(LogLevel::Error));
                let is_warn = matches!(lvl, Some(LogLevel::Warn));
                if is_err {
                    error_events += 1;
                } else if is_warn {
                    warn_events += 1;
                }
                if file_events.len() < MAX_EVENTS_PER_FILE {
                    capturing = true;
                    let text = truncate_trace_line(&bytes_to_cow_str(line), MAX_LINE_CHARS);
                    file_events.push(TraceEventEntry {
                        sort_ts: "9999-99-99 99:99:99".to_string(),
                        display_ts: String::new(),
                        file_order,
                        file_name: fname.clone(),
                        file_path: fpath_str.clone(),
                        line_number,
                        is_error: is_err,
                        is_warn,
                        lines: vec![(line_number, text)],
                    });
                } else {
                    capturing = false;
                    truncated = true;
                }
            }

            Ok(true)
        })?;

        if file_hit {
            involved_files.push(fname);
            all_events.extend(file_events);
        }
    }

    if total_events == 0 {
        return Err(format!(
            "未在已导入日志中找到与 TraceId「{trimmed_id}」相关的记录"
        ));
    }

    // Merge chronologically across services while preserving file/line order on timestamp ties
    all_events.sort_by(|a, b| {
        a.sort_ts
            .cmp(&b.sort_ts)
            .then_with(|| a.file_order.cmp(&b.file_order))
            .then_with(|| a.line_number.cmp(&b.line_number))
    });

    if all_events.len() > MAX_TOTAL_EVENTS {
        all_events.truncate(MAX_TOTAL_EVENTS);
        truncated = true;
    }

    let first_timestamp = all_events
        .iter()
        .find(|e| !e.display_ts.is_empty())
        .map(|e| e.display_ts.clone())
        .unwrap_or_else(|| "未知".to_string());
    let last_timestamp = all_events
        .iter()
        .rev()
        .find(|e| !e.display_ts.is_empty())
        .map(|e| e.display_ts.clone())
        .unwrap_or_else(|| "未知".to_string());

    let first_err = all_events.iter().find(|e| e.is_error);
    let first_error_line = first_err.map(|e| e.line_number);
    let first_error_file_path = first_err.map(|e| e.file_path.clone());
    let _ = all_events.iter().filter(|e| e.is_warn).count();

    let mut timeline_buf = String::new();
    let mut total_chars = 0usize;
    for ev in &all_events {
        for (ln, text) in &ev.lines {
            let entry = format!("[{} L{}] {}\n", ev.file_name, ln, text);
            let entry_chars = entry.chars().count();
            if total_chars + entry_chars > MAX_TOTAL_CHARS {
                truncated = true;
                break;
            }
            timeline_buf.push_str(&entry);
            total_chars += entry_chars;
        }
        if total_chars >= MAX_TOTAL_CHARS {
            break;
        }
    }

    let sanitized = sanitizer::sanitize_text(timeline_buf.trim_end());
    Ok(TraceTimelineSummary {
        trace_id: trimmed_id.to_string(),
        total_events,
        error_events,
        warn_events,
        first_timestamp,
        last_timestamp,
        first_error_line,
        first_error_file_path,
        involved_files,
        sanitized_hits: sanitized.total_hits,
        truncated,
        timeline_preview: sanitized.sanitized_text,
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

fn collect_sanitized_header_sample(line: &[u8]) -> String {
    let text = bytes_to_cow_str(line);
    let clipped = truncate_trace_line(text.trim(), 200);
    sanitizer::sanitize_text(&clipped).sanitized_text
}

fn collect_grounding_from_head_lines<'a, I>(
    lines: I,
    first_timestamp: &mut Option<String>,
    sample_headers: &mut Vec<String>,
) where
    I: Iterator<Item = &'a [u8]>,
{
    const MAX_HEADER_SAMPLES: usize = 3;
    let mut seen_levels: Vec<Option<LogLevel>> = Vec::new();
    let mut fallback_headers: Vec<String> = Vec::new();

    for (idx, raw_line) in lines.take(400).enumerate() {
        let line = strip_line_ending_and_bom(raw_line, idx == 0);
        if line.is_empty() {
            continue;
        }
        if let Some(ts) = LineTimestamp::detect_bytes(line) {
            if first_timestamp.is_none() {
                *first_timestamp = Some(format_line_timestamp(&ts));
            }
            if sample_headers.len() < MAX_HEADER_SAMPLES {
                let lvl = LogLevel::detect_bytes(line);
                if !seen_levels.contains(&lvl) {
                    seen_levels.push(lvl);
                    sample_headers.push(collect_sanitized_header_sample(line));
                } else if fallback_headers.len() < MAX_HEADER_SAMPLES {
                    fallback_headers.push(collect_sanitized_header_sample(line));
                }
            }
        }
        if first_timestamp.is_some()
            && sample_headers.len() >= MAX_HEADER_SAMPLES
            && fallback_headers.len() >= MAX_HEADER_SAMPLES
        {
            break;
        }
    }

    for item in fallback_headers {
        if sample_headers.len() >= MAX_HEADER_SAMPLES {
            break;
        }
        if !sample_headers.iter().any(|existing| existing == &item) {
            sample_headers.push(item);
        }
    }
}

fn find_last_timestamp_in_bytes(buf: &[u8], skip_first_partial: bool) -> Option<String> {
    let slice = if skip_first_partial {
        match memchr::memchr(b'\n', buf) {
            Some(pos) if pos + 1 < buf.len() => &buf[pos + 1..],
            _ => buf,
        }
    } else {
        buf
    };
    for raw_line in slice.rsplit(|&b| b == b'\n').take(400) {
        let line = strip_line_ending_and_bom(raw_line, !skip_first_partial);
        if line.is_empty() {
            continue;
        }
        if let Some(ts) = LineTimestamp::detect_bytes(line) {
            return Some(format_line_timestamp(&ts));
        }
    }
    None
}

/// Extracts minimal, zero-sensitive-body grounding metadata from the log source in < 5ms:
/// - approximate start/end timestamps (head + tail 64KB sampling)
/// - deduplicated Top 10 exception short names
/// - 2~3 sanitized log header lines for timestamp/level/thread format alignment
pub fn extract_search_grounding_meta(
    file_path: Option<&Path>,
    raw_text: Option<&str>,
    top_exceptions: &[String],
) -> SearchGroundingMeta {
    const SAMPLE_WINDOW_BYTES: usize = 64 * 1024;

    let mut cleaned_exceptions: Vec<String> = Vec::new();
    for raw in top_exceptions {
        let short = raw.trim().rsplit('.').next().unwrap_or("").trim();
        if short.is_empty() || short == "ApplicationErrorLog" {
            continue;
        }
        let safe = sanitizer::sanitize_text(short).sanitized_text;
        if !cleaned_exceptions
            .iter()
            .any(|e| e.eq_ignore_ascii_case(&safe))
        {
            cleaned_exceptions.push(safe);
            if cleaned_exceptions.len() >= 10 {
                break;
            }
        }
    }

    let mut first_timestamp: Option<String> = None;
    let mut last_timestamp: Option<String> = None;
    let mut sample_headers: Vec<String> = Vec::new();

    if let Some(path) = file_path {
        let locator = path.to_string_lossy();
        let is_plain_disk = path.is_file()
            && !locator.contains(log_source::VIRTUAL_PATH_SEP)
            && !locator.to_ascii_lowercase().ends_with(".gz");

        if is_plain_disk {
            if let Ok(mut file) = File::open(path) {
                let file_len = file.metadata().map(|m| m.len()).unwrap_or(0);
                let head_len = (file_len as usize).min(SAMPLE_WINDOW_BYTES);
                let mut head_buf = vec![0u8; head_len];
                if head_len > 0 {
                    if let Ok(n) = file.read(&mut head_buf) {
                        head_buf.truncate(n);
                        collect_grounding_from_head_lines(
                            head_buf.split(|&b| b == b'\n'),
                            &mut first_timestamp,
                            &mut sample_headers,
                        );
                        if file_len <= SAMPLE_WINDOW_BYTES as u64 {
                            last_timestamp = find_last_timestamp_in_bytes(&head_buf, false);
                        }
                    }
                }

                if file_len > SAMPLE_WINDOW_BYTES as u64 {
                    let tail_offset = -(SAMPLE_WINDOW_BYTES as i64);
                    if file.seek(SeekFrom::End(tail_offset)).is_ok() {
                        let mut tail_buf = vec![0u8; SAMPLE_WINDOW_BYTES];
                        if let Ok(n) = file.read(&mut tail_buf) {
                            tail_buf.truncate(n);
                            last_timestamp = find_last_timestamp_in_bytes(&tail_buf, true);
                        }
                    }
                }
            }
        } else {
            // Compressed or archive-nested stream: read only head 64KB to keep grounding fast (<10ms).
            let _ = log_source::with_log_reader(&locator, |reader, _meta| {
                let mut head_buf = vec![0u8; SAMPLE_WINDOW_BYTES];
                let mut filled = 0usize;
                while filled < head_buf.len() {
                    match reader.read(&mut head_buf[filled..]) {
                        Ok(0) => break,
                        Ok(n) => filled += n,
                        Err(_) => break,
                    }
                }
                head_buf.truncate(filled);
                collect_grounding_from_head_lines(
                    head_buf.split(|&b| b == b'\n'),
                    &mut first_timestamp,
                    &mut sample_headers,
                );
                last_timestamp = find_last_timestamp_in_bytes(&head_buf, false);
                Ok(())
            });
        }
    } else if let Some(text) = raw_text {
        collect_grounding_from_head_lines(
            text.lines().map(str::as_bytes),
            &mut first_timestamp,
            &mut sample_headers,
        );
        for raw_line in text.lines().rev().take(400) {
            let line = strip_line_ending_and_bom(raw_line.as_bytes(), false);
            if let Some(ts) = LineTimestamp::detect_bytes(line) {
                last_timestamp = Some(format_line_timestamp(&ts));
                break;
            }
        }
    }

    SearchGroundingMeta {
        first_timestamp,
        last_timestamp,
        top_exceptions: cleaned_exceptions,
        sample_headers,
    }
}

pub fn extract_search_grounding_meta_multi(
    file_paths: &[PathBuf],
    raw_text: Option<&str>,
    top_exceptions: &[String],
) -> SearchGroundingMeta {
    if file_paths.is_empty() {
        return extract_search_grounding_meta(None, raw_text, top_exceptions);
    }
    if file_paths.len() == 1 {
        return extract_search_grounding_meta(Some(&file_paths[0]), None, top_exceptions);
    }

    let mut merged = SearchGroundingMeta::default();
    for (idx, path) in file_paths.iter().take(8).enumerate() {
        let one = extract_search_grounding_meta(
            Some(path),
            None,
            if idx == 0 { top_exceptions } else { &[] },
        );
        if idx == 0 {
            merged.top_exceptions = one.top_exceptions;
        }
        if let Some(ft) = one.first_timestamp {
            match &merged.first_timestamp {
                Some(cur) if cur <= &ft => {}
                _ => merged.first_timestamp = Some(ft),
            }
        }
        if let Some(lt) = one.last_timestamp {
            match &merged.last_timestamp {
                Some(cur) if cur >= &lt => {}
                _ => merged.last_timestamp = Some(lt),
            }
        }
        for header in one.sample_headers {
            if merged.sample_headers.len() >= 3 {
                break;
            }
            if !merged.sample_headers.iter().any(|h| h == &header) {
                merged.sample_headers.push(header);
            }
        }
    }
    merged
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

    #[test]
    fn searches_file_and_reads_context_across_eof_without_trailing_newline() {
        let tmp = env::temp_dir().join("log_pilot_eof_no_nl.log");
        let content = "\u{FEFF}[2026-12-03 09:32:18.125] [svc] [I] first line\n[2026-12-03 09:32:19.000] [svc] [E] 直通报销入参 last line";
        fs::write(&tmp, content).unwrap();

        let res = search_log_file(&tmp, "直通报销入参", &SearchFilterOptions::default()).unwrap();
        assert_eq!(res.matched_lines, 1);
        assert_eq!(res.matches[0].line_number, 2);

        let ctx = read_file_context(&tmp, 2, 1, 1, Some("直通报销入参"), false, false).unwrap();
        assert_eq!(ctx.start_line, 1);
        assert_eq!(ctx.end_line, 2);
        assert!(!ctx.has_more_before);
        assert!(!ctx.has_more_after);
        assert_eq!(ctx.lines.len(), 2);
        assert_eq!(ctx.lines[1].ranges.len(), 1);

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn loads_and_exports_exact_lines_by_numbers() {
        let tmp_in = env::temp_dir().join("log_pilot_lines_by_num_in.log");
        let tmp_out = env::temp_dir().join("log_pilot_lines_by_num_out.log");
        let content = "\u{FEFF}2026-12-05 09:00:01 INFO startup\r\n\
2026-12-05 09:00:02 ERROR NullPointerException first\r\n\
2026-12-05 09:00:03 INFO normal\r\n\
2026-12-05 09:00:04 INFO normal2\r\n\
2026-12-05 09:00:05 ERROR NullPointerException second\r\n\
2026-12-05 09:00:06 INFO tail\r\n";
        fs::write(&tmp_in, content).unwrap();

        let loaded = load_lines_by_numbers(
            Some(&tmp_in),
            None,
            &[5, 2, 2, 0],
            Some("NullPointerException"),
            Some(10),
        )
        .unwrap();
        assert_eq!(loaded.matches.len(), 2);
        assert_eq!(loaded.matches[0].line_number, 2);
        assert_eq!(loaded.matches[1].line_number, 5);
        assert_eq!(loaded.matches[0].ranges.len(), 1);
        assert_eq!(loaded.matched_lines, 10);
        assert!(loaded.truncated);

        let exported =
            export_lines_by_numbers(Some(&tmp_in), None, &[5, 2], 1, &tmp_out).unwrap();
        assert_eq!(exported.matched_lines, 2);
        // [1..=3] + [4..=6] merged to [1..=6] => 6 lines
        assert_eq!(exported.exported_lines, 6);
        let written = fs::read_to_string(&tmp_out).unwrap();
        assert!(written.contains("[L2]"));
        assert!(written.contains("[L5]"));

        let _ = fs::remove_file(&tmp_in);
        let _ = fs::remove_file(&tmp_out);
    }

    #[test]
    fn extracts_trace_timeline_with_multiline_stacks_and_sanitization() {
        let log = "\u{FEFF}2026-12-05 10:00:01.100 INFO [http-nio-1] traceId=req-11223344 开始处理报销单 phone=13812345678\r\n\
2026-12-05 10:00:01.150 INFO [http-nio-2] traceId=req-other 其他请求日志\r\n\
2026-12-05 10:00:01.300 WARN [http-nio-1] traceId=req-11223344 下游预算接口耗时较长\r\n\
2026-12-05 10:00:02.400 ERROR [http-nio-1] traceId=req-11223344 调用预算冻结失败\r\n\
java.net.SocketTimeoutException: Read timed out\r\n\
\tat com.bosssoft.expense.client.BudgetFeignClient.freezeQuota(BudgetFeignClient.java:74)\r\n\
2026-12-05 10:00:02.500 ERROR [http-nio-1] traceId=req-11223344 报销提交中断\r\n\
java.lang.NullPointerException: budgetLimit is null\r\n\
2026-12-05 10:00:02.600 INFO [http-nio-2] traceId=req-other 结束\r\n";

        let summary = extract_trace_timeline(None, Some(log), "req-11223344").unwrap();
        assert_eq!(summary.trace_id, "req-11223344");
        assert_eq!(summary.total_events, 4);
        assert_eq!(summary.error_events, 2);
        assert_eq!(summary.warn_events, 1);
        assert_eq!(summary.first_error_line, Some(4));
        assert_eq!(summary.first_timestamp, "2026-12-05 10:00:01");
        assert_eq!(summary.last_timestamp, "2026-12-05 10:00:02");
        assert!(summary.sanitized_hits >= 1);
        assert!(!summary.timeline_preview.contains("13812345678"));
        assert!(summary.timeline_preview.contains("SocketTimeoutException"));
        assert!(summary.timeline_preview.contains("BudgetFeignClient.java:74"));
        assert!(!summary.timeline_preview.contains("req-other"));
    }

    #[test]
    fn validates_time_bounds_strictly() {
        assert_eq!(validate_time_bound("10:30", false).unwrap(), Some("10:30".to_string()));
        assert_eq!(
            validate_time_bound("2026-12-05T10:30:45", true).unwrap(),
            Some("2026-12-05 10:30:45".to_string())
        );
        assert_eq!(validate_time_bound("   ", false).unwrap(), None);
        assert!(validate_time_bound("25:00", false).is_err());
        assert!(validate_time_bound("10:75", true).is_err());
        assert!(validate_time_bound("2026-13-01 10:00", false).is_err());
        assert!(validate_time_bound("not-a-time", false).is_err());
    }

    #[test]
    fn extracts_grounding_meta_with_sanitization_and_tail_sampling() {
        let raw = "\u{FEFF}2026-12-05 10:00:01 INFO [http-nio-1] user phone=13812345678 ip=10.20.30.40\r\n\
2026-12-05 10:15:20 WARN [http-nio-2] 预算服务响应缓慢\r\n\
2026-12-05 10:45:59 ERROR [http-nio-3] Feign 调用超时\r\n";

        let meta = extract_search_grounding_meta(
            None,
            Some(raw),
            &[
                "java.net.SocketTimeoutException".to_string(),
                "ApplicationErrorLog".to_string(),
                "SocketTimeoutException".to_string(),
                "com.gov.UnifiedFeignInvokeException".to_string(),
            ],
        );
        assert_eq!(meta.first_timestamp.as_deref(), Some("2026-12-05 10:00:01"));
        assert_eq!(meta.last_timestamp.as_deref(), Some("2026-12-05 10:45:59"));
        assert_eq!(
            meta.top_exceptions,
            vec![
                "SocketTimeoutException".to_string(),
                "UnifiedFeignInvokeException".to_string()
            ]
        );
        assert_eq!(meta.sample_headers.len(), 3);
        let joined = meta.sample_headers.join("\n");
        assert!(!joined.contains("13812345678"));
        assert!(!joined.contains("10.20.30.40"));
        assert!(joined.contains("[PHONE_REDACTED]"));

        // Large file (> 64KB) head + tail sampling
        let tmp = env::temp_dir().join("log_pilot_grounding_large.log");
        let mut big = String::from("2026-12-05 08:00:00 INFO startup\n");
        for i in 0..1600 {
            big.push_str(&format!(
                "2026-12-05 09:00:00 INFO [worker-1] filler padding line number {i:04} abcdefghijklmnopqrstuvwxyz\n"
            ));
        }
        big.push_str("2026-12-05 18:59:59 ERROR shutdown timeout\n");
        fs::write(&tmp, &big).unwrap();

        let file_meta = extract_search_grounding_meta(Some(&tmp), None, &[]);
        assert_eq!(file_meta.first_timestamp.as_deref(), Some("2026-12-05 08:00:00"));
        assert_eq!(file_meta.last_timestamp.as_deref(), Some("2026-12-05 18:59:59"));
        assert!(!file_meta.sample_headers.is_empty());

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn supports_same_line_and_search_with_or_precedence_and_distinct_colors() {
        let log = "\
2026-12-08 15:50:01 INFO [TID: 916a5d6ffdbe4240baf05cde50e1b9f6.181.17967132307780695] 开始处理请求\n\
2026-12-08 15:50:02 ERROR [TID: other-trace] 查询不到经济事项 [5956]\n\
2026-12-08 15:50:03 ERROR [TID: 916a5d6ffdbe4240baf05cde50e1b9f6.181.17967132307780695] 查询不到经济事项 [5956]\n\
2026-12-08 15:50:04 ERROR 经济事项校验失败 trace=916a5d6ffdbe4240baf05cde50e1b9f6.181.17967132307780695\n\
2026-12-08 15:50:05 WARN Feign timeout fallback\n";

        // 1. `&` and `&&` both match regardless of term order on the same line
        // 916a5d6ffdbe4240baf05cde50e1b9f6.181.17967132307780695 & 经济事项 | Feign & timeout   等价于 (TraceId AND 经济事项) OR (Feign AND timeout)
        for q in [
            "916a5d6ffdbe4240baf05cde50e1b9f6.181.17967132307780695 & 经济事项",
            "916a5d6ffdbe4240baf05cde50e1b9f6.181.17967132307780695 && 经济事项",
        ] {
            let res = search_raw_text(log, q, &SearchFilterOptions::default()).unwrap();
            assert_eq!(res.matched_lines, 2);
            assert_eq!(res.matches[0].line_number, 3);
            assert_eq!(res.matches[1].line_number, 4);
            assert_eq!(
                res.terms,
                vec![
                    "916a5d6ffdbe4240baf05cde50e1b9f6.181.17967132307780695",
                    "经济事项"
                ]
            );
            // Independent multi-color highlight spans on both lines (not highlighting everything in between)
            assert_eq!(res.matches[0].ranges.len(), 2);
            assert_eq!(res.matches[0].ranges[0].color_index, 0);
            assert_eq!(res.matches[0].ranges[1].color_index, 1);
            assert_eq!(res.matches[1].ranges.len(), 2);
            assert_eq!(res.matches[1].ranges[0].color_index, 1);
            assert_eq!(res.matches[1].ranges[1].color_index, 0);
        }

        // 2. Mixed precedence: `(A & B) | C`
        let mixed = search_raw_text(
            log,
            "916a5d6ffdbe4240baf05cde50e1b9f6.181.17967132307780695 & 经济事项 | Feign",
            &SearchFilterOptions::default(),
        )
        .unwrap();
        assert_eq!(mixed.matched_lines, 3);
        let nums: Vec<usize> = mixed.matches.iter().map(|m| m.line_number).collect();
        assert_eq!(nums, vec![3, 4, 5]);

        // 3. Overlapping substrings in AND query (e.g. `foo & foobar`)
        let overlap_log = "only foo here\nnow foobar appears\n";
        let overlap =
            search_raw_text(overlap_log, "foo & foobar", &SearchFilterOptions::default()).unwrap();
        assert_eq!(overlap.matched_lines, 1);
        assert_eq!(overlap.matches[0].line_number, 2);

        // 4. Regex mode keeps `&` literal
        let regex_log = "url=a=1&b=2\na=1 only b=2\n";
        let regex_opts = SearchFilterOptions {
            use_regex: true,
            ..Default::default()
        };
        let regex_res = search_raw_text(regex_log, "a=1&b=2", &regex_opts).unwrap();
        assert_eq!(regex_res.matched_lines, 1);
        assert_eq!(regex_res.matches[0].line_number, 1);
    }

    #[test]
    fn searches_exports_and_merges_trace_timeline_across_multiple_files() {
        let tmp_a = env::temp_dir().join("log_pilot_multi_svc_a.log");
        let tmp_b = env::temp_dir().join("log_pilot_multi_svc_b.log");
        let tmp_out = env::temp_dir().join("log_pilot_multi_export.log");

        let log_a = "\u{FEFF}2026-12-09 10:00:01 INFO [svc-a] [TID: TR-MULTI-01] 发起直通报销请求 phone=13812345678\r\n\
2026-12-09 10:00:04 ERROR [svc-a] [TID: TR-MULTI-01] 直通报销 Feign 回调失败\r\n\
2026-12-09 10:00:05 INFO [svc-a] normal heartbeat\r\n";

        let log_b = "2026-12-09 10:00:02 INFO [svc-b] [TID: TR-MULTI-01] 收到直通报销入参\n\
2026-12-09 10:00:03 ERROR [svc-b] [TID: TR-MULTI-01] 直通预算校验超时\n\
java.net.SocketTimeoutException: Read timed out\n\
2026-12-09 10:00:09 INFO [svc-b] tail line\n";

        fs::write(&tmp_a, log_a).unwrap();
        fs::write(&tmp_b, log_b).unwrap();

        let paths = vec![tmp_a.clone(), tmp_b.clone()];

        // 1. Multi-file search preserves file order & populates file_path / file_name
        let res = search_log_files(
            &paths,
            "TR-MULTI-01 & 直通",
            &SearchFilterOptions::default(),
        )
        .unwrap();
        assert_eq!(res.matched_lines, 4);
        assert_eq!(
            res.matches[0].file_name.as_deref(),
            Some("log_pilot_multi_svc_a.log")
        );
        assert_eq!(res.matches[0].line_number, 1);
        assert_eq!(
            res.matches[1].file_name.as_deref(),
            Some("log_pilot_multi_svc_a.log")
        );
        assert_eq!(res.matches[1].line_number, 2);
        assert_eq!(
            res.matches[2].file_name.as_deref(),
            Some("log_pilot_multi_svc_b.log")
        );
        assert_eq!(res.matches[2].line_number, 1);
        assert_eq!(res.matches[3].line_number, 2);

        // 2. Multi-file load_lines_by_file_targets
        let targets = vec![
            FileLineTarget {
                file_path: tmp_a.to_string_lossy().into_owned(),
                line_numbers: vec![2],
            },
            FileLineTarget {
                file_path: tmp_b.to_string_lossy().into_owned(),
                line_numbers: vec![2],
            },
        ];
        let loaded = load_lines_by_file_targets(&targets, Some("直通"), Some(2)).unwrap();
        assert_eq!(loaded.matches.len(), 2);
        assert_eq!(
            loaded.matches[0].file_name.as_deref(),
            Some("log_pilot_multi_svc_a.log")
        );
        assert_eq!(
            loaded.matches[1].file_name.as_deref(),
            Some("log_pilot_multi_svc_b.log")
        );

        // 3. Multi-file sectioned export
        let exported = export_filtered_logs_multi(
            &paths,
            "TR-MULTI-01 & 直通",
            &SearchFilterOptions {
                level: Some("ERROR".to_string()),
                ..Default::default()
            },
            0,
            &tmp_out,
        )
        .unwrap();
        assert_eq!(exported.matched_lines, 2);
        let written = fs::read_to_string(&tmp_out).unwrap();
        assert!(written.contains("log_pilot_multi_svc_a.log"));
        assert!(written.contains("log_pilot_multi_svc_b.log"));

        // 4. Multi-file TraceId timeline merges chronologically across services
        let trace = extract_trace_timeline_multi(&paths, None, "TR-MULTI-01").unwrap();
        assert_eq!(trace.total_events, 4);
        assert_eq!(trace.error_events, 2);
        assert_eq!(trace.involved_files.len(), 2);
        assert_eq!(trace.first_timestamp, "2026-12-09 10:00:01");
        assert_eq!(trace.last_timestamp, "2026-12-09 10:00:04");
        // Earliest error occurred at 10:00:03 in svc_b (line 2), before svc_a's 10:00:04!
        assert_eq!(trace.first_error_line, Some(2));
        assert_eq!(
            trace.first_error_file_path.as_deref(),
            Some(tmp_b.to_string_lossy().as_ref())
        );
        assert!(!trace.timeline_preview.contains("13812345678"));
        assert!(trace.timeline_preview.contains("[log_pilot_multi_svc_b.log L2]"));
        let idx_b_err = trace
            .timeline_preview
            .find("[log_pilot_multi_svc_b.log L2]")
            .unwrap();
        let idx_a_err = trace
            .timeline_preview
            .find("[log_pilot_multi_svc_a.log L2]")
            .unwrap();
        assert!(idx_b_err < idx_a_err);

        // 5. Multi-file grounding merges earliest & latest timestamps
        let meta = extract_search_grounding_meta_multi(&paths, None, &[]);
        assert_eq!(meta.first_timestamp.as_deref(), Some("2026-12-09 10:00:01"));
        assert_eq!(meta.last_timestamp.as_deref(), Some("2026-12-09 10:00:09"));

        let _ = fs::remove_file(&tmp_a);
        let _ = fs::remove_file(&tmp_b);
        let _ = fs::remove_file(&tmp_out);
    }

    #[test]
    fn water_fill_fair_quota_prevents_early_slice_starvation() {
        let quotas = compute_water_fill_quotas(&[800, 120, 40, 600, 15], 1000);
        assert_eq!(quotas.iter().sum::<usize>(), 1000);
        assert_eq!(quotas[1], 120);
        assert_eq!(quotas[2], 40);
        assert_eq!(quotas[4], 15);
        assert!(quotas[0] >= 412 && quotas[3] >= 412);
    }

    #[test]
    fn end_to_end_zip_with_log_gz_slices_parse_search_context_and_trace() {
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        use zip::ZipWriter;

        let gz = |s: &str| {
            let mut enc = GzEncoder::new(Vec::new(), Compression::default());
            enc.write_all(s.as_bytes()).unwrap();
            enc.finish().unwrap()
        };

        let dir = std::env::temp_dir().join(format!(
            "logpilot_e2e_zip_gz_{}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&dir);
        let zip_path = dir.join("root@192.168.224.102-2 (2).zip");

        let slice1 = "\
2026-12-16 17:01:00.100 INFO  [http-1] traceId=TR-ZIP-99 报销单开始提交
2026-12-16 17:01:02.200 ERROR [http-1] traceId=TR-ZIP-99 报销校验失败
java.lang.IllegalStateException: budget locked
\tat com.bosssoft.expense.BudgetService.lock(BudgetService.java:42)
";
        let slice2 = "\
2026-12-16 17:15:00.100 INFO  [http-2] traceId=TR-ZIP-99 补偿重试中
2026-12-16 17:15:05.500 ERROR [http-2] traceId=TR-ZIP-99 报销回调超时
java.net.SocketTimeoutException: Read timed out
\tat com.bosssoft.expense.PayClient.call(PayClient.java:88)
";

        {
            let file = File::create(&zip_path).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            zw.start_file(
                "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-2.log.gz",
                opts,
            )
            .unwrap();
            zw.write_all(&gz(slice2)).unwrap();
            zw.start_file(
                "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-1.log.gz",
                opts,
            )
            .unwrap();
            zw.write_all(&gz(slice1)).unwrap();
            zw.finish().unwrap();
        }

        let resolved =
            crate::log_source::resolve_log_inputs(&[zip_path.to_string_lossy().into_owned()])
                .unwrap();
        assert_eq!(resolved.entries.len(), 2);
        let p1 = PathBuf::from(&resolved.entries[0].locator);
        let p2 = PathBuf::from(&resolved.entries[1].locator);

        // 1. Parse each nested .log.gz slice
        let scan1 = crate::log_parser::parse_log_file(&p1, "com.bosssoft", 50, |_| {}).unwrap();
        assert_eq!(scan1.total_lines, 4);
        assert_eq!(scan1.clusters.len(), 1);
        assert_eq!(
            scan1.first_timestamp.as_deref(),
            Some("2026-12-16 17:01:00.100")
        );

        // 2. Multi-slice search with timestamp attachment & fair quota
        let search = search_log_files(
            &[p1.clone(), p2.clone()],
            "TR-ZIP-99",
            &SearchFilterOptions {
                max_results: 2,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(search.matched_lines, 4);
        assert_eq!(search.matches.len(), 2);
        assert!(search.fair_quota_applied);
        // Fair quota guarantees 1 match from slice 1 and 1 match from slice 2!
        assert_eq!(search.matches[0].file_path.as_deref(), Some(p1.to_string_lossy().as_ref()));
        assert_eq!(search.matches[1].file_path.as_deref(), Some(p2.to_string_lossy().as_ref()));
        assert_eq!(search.matches[0].timestamp.as_deref(), Some("2026-12-16 17:01:00"));
        assert_eq!(search.matches[1].timestamp.as_deref(), Some("2026-12-16 17:15:00"));

        // 3. Context read directly inside zip -> .log.gz
        let ctx = read_file_context(&p2, 2, 1, 2, Some("超时"), false, false).unwrap();
        assert_eq!(ctx.lines.len(), 4);
        assert!(ctx.lines[1].is_target);
        assert!(ctx.lines[1].content.contains("报销回调超时"));

        // 4. TraceId timeline across nested .log.gz slices
        let trace = extract_trace_timeline_multi(&[p1, p2], None, "TR-ZIP-99").unwrap();
        assert_eq!(trace.total_events, 4);
        assert_eq!(trace.error_events, 2);
        assert_eq!(trace.involved_files.len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
