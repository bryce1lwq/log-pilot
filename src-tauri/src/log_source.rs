use crate::models::{ResolvedLogEntry, ResolvedLogInputsResult, SkippedLogEntry};
use flate2::read::MultiGzDecoder;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::fs::{self, File};
use std::io::{self, BufReader, Cursor, ErrorKind, Read, Seek};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use zip::ZipArchive;

pub const VIRTUAL_PATH_SEP: &str = "!/";
pub const MAX_ARCHIVE_DEPTH: usize = 4;
pub const MAX_EXPANDED_ENTRIES_PER_BATCH: usize = 100;
pub const MAX_NESTED_ZIP_RAM_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_UNCOMPRESSED_STREAM_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const BINARY_SNIFF_BYTES: usize = 4096;

#[derive(Debug, Clone)]
pub struct LogStreamMeta {
    pub display_name: String,
    pub compressed_size_bytes: Option<u64>,
    pub estimated_total_bytes: u64,
    pub is_compressed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContainerKind {
    Plain,
    Gzip,
    Zip,
    Tar,
    TarGz,
}

#[derive(Debug, Clone)]
struct GroupContext {
    id: String,
    name: String,
    kind: String,
}

struct ResolveCollector {
    entries: Vec<ResolvedLogEntry>,
    skipped: Vec<SkippedLogEntry>,
    truncated_by_limit: bool,
    max_entries: usize,
}

impl ResolveCollector {
    fn new(max_entries: usize) -> Self {
        Self {
            entries: Vec::new(),
            skipped: Vec::new(),
            truncated_by_limit: false,
            max_entries,
        }
    }

    fn is_full(&self) -> bool {
        self.entries.len() >= self.max_entries
    }

    fn push_entry(&mut self, entry: ResolvedLogEntry) -> bool {
        if self.entries.len() >= self.max_entries {
            self.truncated_by_limit = true;
            return false;
        }
        self.entries.push(entry);
        true
    }

    fn push_skipped(&mut self, path: impl Into<String>, reason: impl Into<String>) {
        if self.skipped.len() < 200 {
            self.skipped.push(SkippedLogEntry {
                path: path.into(),
                reason: reason.into(),
            });
        }
    }
}

/// Extracts the clean final filename from either a disk path (Unix/Windows)
/// or a virtual archive locator (`host.zip!/dir/slice-1.log.gz`).
pub fn display_name_from_locator(locator: &str) -> String {
    let tail = locator
        .rsplit(VIRTUAL_PATH_SEP)
        .next()
        .unwrap_or(locator);
    let normalized = tail.replace('\\', "/");
    normalized
        .rsplit('/')
        .find(|seg| !seg.is_empty())
        .unwrap_or("unknown.log")
        .to_string()
}

/// Parses a locator into `(host_file_path, nested_entry_segments)`.
/// Safely handles macOS & Windows paths (including drive letters and host paths containing `!`).
pub fn parse_virtual_locator(raw: &str) -> Result<(PathBuf, Vec<String>), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("日志文件路径为空".to_string());
    }

    // If the entire string exists as a file on disk, treat it as a direct disk file.
    if Path::new(trimmed).is_file() {
        return Ok((PathBuf::from(trimmed), Vec::new()));
    }

    if !trimmed.contains(VIRTUAL_PATH_SEP) {
        return Ok((PathBuf::from(trimmed), Vec::new()));
    }

    // Search for the earliest `!/` boundary where the left prefix is an existing host file.
    let mut search_from = 0usize;
    let mut chosen_split: Option<usize> = None;
    while let Some(rel_idx) = trimmed[search_from..].find(VIRTUAL_PATH_SEP) {
        let abs_idx = search_from + rel_idx;
        let candidate_host = &trimmed[..abs_idx];
        if Path::new(candidate_host).is_file() {
            chosen_split = Some(abs_idx);
            break;
        }
        search_from = abs_idx + VIRTUAL_PATH_SEP.len();
    }

    let split_idx = match chosen_split {
        Some(idx) => idx,
        None => trimmed
            .find(VIRTUAL_PATH_SEP)
            .ok_or_else(|| format!("无效的日志虚拟路径: {trimmed}"))?,
    };

    let host_path = PathBuf::from(&trimmed[..split_idx]);
    let rest = &trimmed[split_idx + VIRTUAL_PATH_SEP.len()..];
    let mut segments = Vec::new();
    for seg in rest.split(VIRTUAL_PATH_SEP) {
        let normalized = normalize_archive_entry_path(seg)?;
        segments.push(normalized);
    }

    if segments.is_empty() {
        return Err(format!("压缩包内部条目路径为空: {trimmed}"));
    }

    Ok((host_path, segments))
}

fn normalize_archive_entry_path(raw: &str) -> Result<String, String> {
    let replaced = raw.replace('\\', "/");
    let trimmed = replaced.trim_start_matches('/');
    if trimmed.is_empty() {
        return Err("压缩包条目路径为空".to_string());
    }
    for part in trimmed.split('/') {
        if part == ".." {
            return Err(format!("拒绝不安全的压缩包路径穿越条目: {raw}"));
        }
    }
    Ok(trimmed.to_string())
}

fn join_virtual_locator(base: &str, inner_entry: &str) -> String {
    let clean_inner = inner_entry.replace('\\', "/");
    let clean_inner = clean_inner.trim_start_matches('/');
    format!("{base}{VIRTUAL_PATH_SEP}{clean_inner}")
}

fn normalize_group_id(path: &Path) -> String {
    let normalized = path.to_string_lossy().replace('\\', "/");
    #[cfg(target_os = "windows")]
    {
        normalized.to_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        normalized
    }
}

fn detect_container_kind_by_name(name: &str) -> ContainerKind {
    let lower = name.trim().to_ascii_lowercase();
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        ContainerKind::TarGz
    } else if lower.ends_with(".tar") {
        ContainerKind::Tar
    } else if lower.ends_with(".zip") {
        ContainerKind::Zip
    } else if lower.ends_with(".gz") {
        ContainerKind::Gzip
    } else {
        ContainerKind::Plain
    }
}

fn detect_disk_file_container_kind(path: &Path) -> ContainerKind {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let by_ext = detect_container_kind_by_name(&name);
    if by_ext != ContainerKind::Plain {
        return by_ext;
    }

    // Fallback magic-byte sniffing for extensionless or renamed compressed files.
    if let Ok(mut f) = File::open(path) {
        let mut magic = [0u8; 4];
        if let Ok(n) = f.read(&mut magic) {
            if n >= 2 && magic[0] == 0x1F && magic[1] == 0x8B {
                return ContainerKind::Gzip;
            }
            if n >= 4
                && magic[0] == 0x50
                && magic[1] == 0x4B
                && (magic[2] == 0x03 || magic[2] == 0x05)
                && (magic[3] == 0x04 || magic[3] == 0x06)
            {
                return ContainerKind::Zip;
            }
        }
    }

    ContainerKind::Plain
}

fn is_known_text_log_name(name: &str) -> bool {
    let mut lower = name.trim().to_ascii_lowercase();
    if let Some(stripped) = lower.strip_suffix(".gz") {
        lower = stripped.to_string();
    }
    const TEXT_EXTS: &[&str] = &[
        ".log", ".txt", ".out", ".err", ".json", ".ndjson", ".jsonl", ".xml", ".csv", ".trace",
        ".stack", ".dump",
    ];
    if TEXT_EXTS.iter().any(|ext| lower.ends_with(ext)) {
        return true;
    }
    // Common rolling log pattern like `catalina.out.2026-12-05` or `app.log.1`
    lower.contains(".log.") || lower.contains(".out.")
}

fn is_known_binary_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    const BINARY_EXTS: &[&str] = &[
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".ico", ".tiff", ".svg", ".pdf",
        ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".exe", ".dll", ".so", ".dylib",
        ".class", ".jar", ".war", ".ear", ".pyc", ".pyo", ".o", ".a", ".lib", ".wasm", ".mp3",
        ".mp4", ".mov", ".avi", ".mkv", ".flv", ".wav", ".sqlite", ".sqlite3", ".db", ".hprof",
        ".bin", ".dat", ".woff", ".woff2", ".ttf", ".otf", ".eot", ".7z", ".rar", ".xz", ".bz2",
        ".zst", ".dmg", ".pkg", ".iso", ".apk", ".ipa",
    ];
    BINARY_EXTS.iter().any(|ext| lower.ends_with(ext))
}

fn should_skip_junk_path(rel_path: &str) -> Option<&'static str> {
    let normalized = rel_path.replace('\\', "/");
    let trimmed = normalized.trim_matches('/');
    if trimmed.is_empty() {
        return Some("空路径条目");
    }
    for seg in trimmed.split('/') {
        if seg == "__MACOSX" || seg == ".git" || seg == ".svn" || seg == "node_modules" {
            return Some("系统或构建元数据目录");
        }
        if seg == ".." {
            return Some("不安全的相对路径条目");
        }
    }
    let base = trimmed.rsplit('/').next().unwrap_or(trimmed);
    if base.starts_with("._")
        || base.eq_ignore_ascii_case(".DS_Store")
        || base.eq_ignore_ascii_case("Thumbs.db")
        || base.eq_ignore_ascii_case("desktop.ini")
    {
        return Some("系统隐藏元数据文件");
    }
    if base.starts_with('.') {
        return Some("隐藏文件");
    }
    if is_known_binary_name(base) {
        return Some("非日志二进制文件");
    }
    None
}

fn looks_like_binary_bytes(sample: &[u8]) -> bool {
    if sample.is_empty() {
        return false;
    }
    // Allow UTF-16 BOM
    if sample.starts_with(&[0xFF, 0xFE]) || sample.starts_with(&[0xFE, 0xFF]) {
        return false;
    }
    let mut control_count = 0usize;
    for &b in sample {
        if b == 0x00 {
            return true;
        }
        if b < 0x20 && b != b'\n' && b != b'\r' && b != b'\t' && b != 0x0C && b != 0x1B {
            control_count += 1;
        }
    }
    control_count * 100 > sample.len() * 30
}

fn sniff_reader_is_binary(reader: &mut dyn Read) -> Result<bool, String> {
    let mut buf = [0u8; BINARY_SNIFF_BYTES];
    let mut filled = 0usize;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => {
                if filled > 0 {
                    break;
                }
                return Err(e.to_string());
            }
        }
    }
    Ok(looks_like_binary_bytes(&buf[..filled]))
}

fn push_compression_tag(chain: &[&str], extra: Option<&str>) -> Option<String> {
    let mut parts: Vec<&str> = chain.to_vec();
    if let Some(tag) = extra {
        parts.push(tag);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("+"))
    }
}

/// Natural alphanumeric comparator tailored for rolling log slice names:
/// e.g. `...-2026121617-1.log.gz` < `...-2026121617-2.log.gz` < `...-2026121617-10.log.gz`,
/// and `app.2026-12-05.0.log.gz` < `app.2026-12-05.1.log.gz`.
pub fn natural_slice_cmp(a: &str, b: &str) -> Ordering {
    let stem_a = strip_slice_suffixes(a);
    let stem_b = strip_slice_suffixes(b);
    natural_str_cmp(stem_a, stem_b).then_with(|| natural_str_cmp(a, b))
}

fn strip_slice_suffixes(name: &str) -> &str {
    let mut s = name;
    for _ in 0..3 {
        let lower = s.to_ascii_lowercase();
        if lower.ends_with(".gz") {
            s = &s[..s.len() - 3];
        } else if lower.ends_with(".log") || lower.ends_with(".txt") || lower.ends_with(".out") {
            s = &s[..s.len() - 4];
        } else {
            break;
        }
    }
    s
}

fn natural_str_cmp(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut ia = 0usize;
    let mut ib = 0usize;

    while ia < ab.len() && ib < bb.len() {
        let da = ab[ia].is_ascii_digit();
        let db = bb[ib].is_ascii_digit();

        if da && db {
            let start_a = ia;
            while ia < ab.len() && ab[ia].is_ascii_digit() {
                ia += 1;
            }
            let start_b = ib;
            while ib < bb.len() && bb[ib].is_ascii_digit() {
                ib += 1;
            }
            let run_a = &ab[start_a..ia];
            let run_b = &bb[start_b..ib];
            let trimmed_a = trim_leading_zeros(run_a);
            let trimmed_b = trim_leading_zeros(run_b);

            let ord = trimmed_a
                .len()
                .cmp(&trimmed_b.len())
                .then_with(|| trimmed_a.cmp(trimmed_b))
                .then_with(|| run_a.len().cmp(&run_b.len()));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            let ca = ab[ia].to_ascii_lowercase();
            let cb = bb[ib].to_ascii_lowercase();
            let ord = ca.cmp(&cb);
            if ord != Ordering::Equal {
                return ord;
            }
            ia += 1;
            ib += 1;
        }
    }

    (ab.len() - ia).cmp(&(bb.len() - ib))
}

#[inline]
fn trim_leading_zeros(digits: &[u8]) -> &[u8] {
    let first_non_zero = digits
        .iter()
        .position(|&b| b != b'0')
        .unwrap_or(digits.len().saturating_sub(1));
    &digits[first_non_zero..]
}

/// Resolves a batch of user-dropped/selected paths (plain files, `.gz`, `.zip`, `.tar.gz`/`.tgz`,
/// `.tar`, nested archives, and directories) into an ordered list of scannable log entries.
pub fn resolve_log_inputs(paths: &[String]) -> Result<ResolvedLogInputsResult, String> {
    resolve_log_inputs_with_limit(paths, MAX_EXPANDED_ENTRIES_PER_BATCH)
}

fn resolve_log_inputs_with_limit(
    paths: &[String],
    max_entries: usize,
) -> Result<ResolvedLogInputsResult, String> {
    let mut collector = ResolveCollector::new(max_entries);

    // Sort top-level inputs naturally so multi-select slice batches arrive in chronological order.
    let mut sorted_inputs: Vec<String> = paths
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    sorted_inputs.sort_by(|a, b| {
        let name_a = display_name_from_locator(a);
        let name_b = display_name_from_locator(b);
        natural_slice_cmp(&name_a, &name_b).then_with(|| a.cmp(b))
    });

    for raw in sorted_inputs {
        if collector.is_full() {
            collector.truncated_by_limit = true;
            break;
        }
        let path = PathBuf::from(&raw);
        if !path.exists() {
            collector.push_skipped(&raw, "文件或目录不存在");
            continue;
        }
        if path.is_dir() {
            let group = GroupContext {
                id: normalize_group_id(&path),
                name: path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| raw.clone()),
                kind: "dir".to_string(),
            };
            resolve_directory(&path, &group, 0, &mut collector);
        } else if path.is_file() {
            resolve_disk_file(&path, None, 0, &mut collector);
        } else {
            collector.push_skipped(&raw, "不支持的特殊文件系统对象");
        }
    }

    Ok(ResolvedLogInputsResult {
        entries: collector.entries,
        skipped: collector.skipped,
        truncated_by_limit: collector.truncated_by_limit,
    })
}

fn resolve_directory(
    dir: &Path,
    group: &GroupContext,
    depth: usize,
    collector: &mut ResolveCollector,
) {
    if depth > MAX_ARCHIVE_DEPTH {
        collector.push_skipped(
            dir.to_string_lossy(),
            format!("目录或嵌套层级超过最大限制 ({MAX_ARCHIVE_DEPTH} 层)"),
        );
        return;
    }

    let read_dir = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => {
            collector.push_skipped(dir.to_string_lossy(), format!("无法读取目录: {e}"));
            return;
        }
    };

    let mut children: Vec<PathBuf> = read_dir
        .filter_map(|res| res.ok().map(|e| e.path()))
        .collect();
    children.sort_by(|a, b| {
        let na = a
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let nb = b
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        natural_slice_cmp(&na, &nb)
    });

    for child in children {
        if collector.is_full() {
            collector.truncated_by_limit = true;
            return;
        }
        let name = child
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();

        if child.is_dir() {
            if name == "__MACOSX"
                || name == ".git"
                || name == ".svn"
                || name == "node_modules"
                || name.starts_with('.')
            {
                continue;
            }
            resolve_directory(&child, group, depth + 1, collector);
        } else if child.is_file() {
            if let Some(reason) = should_skip_junk_path(&name) {
                collector.push_skipped(child.to_string_lossy(), reason);
                continue;
            }
            resolve_disk_file(&child, Some(group), depth, collector);
        }
    }
}

fn resolve_disk_file(
    path: &Path,
    parent_group: Option<&GroupContext>,
    depth: usize,
    collector: &mut ResolveCollector,
) {
    let raw_locator = path.to_string_lossy().into_owned();
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "unknown.log".to_string());
    let file_size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);

    // If directly dropped (not from folder), still guard against known binary files unless archive
    let kind = detect_disk_file_container_kind(path);
    if kind == ContainerKind::Plain && is_known_binary_name(&file_name) {
        collector.push_skipped(&raw_locator, "非日志二进制文件");
        return;
    }

    match kind {
        ContainerKind::Plain => {
            if parent_group.is_some() && !is_known_text_log_name(&file_name) {
                if let Ok(mut f) = File::open(path) {
                    if matches!(sniff_reader_is_binary(&mut f), Ok(true)) {
                        collector.push_skipped(&raw_locator, "疑似二进制文件");
                        return;
                    }
                }
            }
            collector.push_entry(ResolvedLogEntry {
                locator: raw_locator,
                display_name: file_name.clone(),
                raw_entry_name: file_name,
                group_id: parent_group.map(|g| g.id.clone()),
                group_name: parent_group.map(|g| g.name.clone()),
                group_kind: parent_group.map(|g| g.kind.clone()),
                compression: None,
                source_size_bytes: file_size,
            });
        }
        ContainerKind::Gzip => {
            collector.push_entry(ResolvedLogEntry {
                locator: raw_locator,
                display_name: file_name.clone(),
                raw_entry_name: file_name,
                group_id: parent_group.map(|g| g.id.clone()),
                group_name: parent_group.map(|g| g.name.clone()),
                group_kind: parent_group.map(|g| g.kind.clone()),
                compression: Some("gz".to_string()),
                source_size_bytes: file_size,
            });
        }
        ContainerKind::Zip => {
            let own_group = GroupContext {
                id: normalize_group_id(path),
                name: file_name,
                kind: "zip".to_string(),
            };
            let effective_group = parent_group.unwrap_or(&own_group);
            let file = match File::open(path) {
                Ok(f) => f,
                Err(e) => {
                    collector.push_skipped(&raw_locator, format!("无法打开 ZIP 文件: {e}"));
                    return;
                }
            };
            resolve_zip_reader(
                file,
                &raw_locator,
                effective_group,
                &["zip"],
                depth + 1,
                collector,
            );
        }
        ContainerKind::Tar => {
            let own_group = GroupContext {
                id: normalize_group_id(path),
                name: file_name,
                kind: "tar".to_string(),
            };
            let effective_group = parent_group.unwrap_or(&own_group);
            let file = match File::open(path) {
                Ok(f) => f,
                Err(e) => {
                    collector.push_skipped(&raw_locator, format!("无法打开 TAR 文件: {e}"));
                    return;
                }
            };
            let mut reader = BufReader::new(file);
            resolve_tar_reader(
                &mut reader,
                &raw_locator,
                effective_group,
                &["tar"],
                depth + 1,
                collector,
            );
        }
        ContainerKind::TarGz => {
            let own_group = GroupContext {
                id: normalize_group_id(path),
                name: file_name,
                kind: "targz".to_string(),
            };
            let effective_group = parent_group.unwrap_or(&own_group);
            let file = match File::open(path) {
                Ok(f) => f,
                Err(e) => {
                    collector.push_skipped(&raw_locator, format!("无法打开 TAR.GZ 文件: {e}"));
                    return;
                }
            };
            let mut gz = MultiGzDecoder::new(BufReader::new(file));
            resolve_tar_reader(
                &mut gz,
                &raw_locator,
                effective_group,
                &["tar.gz"],
                depth + 1,
                collector,
            );
        }
    }
}

fn resolve_zip_reader<R: Read + Seek>(
    reader: R,
    base_locator: &str,
    group: &GroupContext,
    chain: &[&str],
    depth: usize,
    collector: &mut ResolveCollector,
) {
    if depth > MAX_ARCHIVE_DEPTH {
        collector.push_skipped(
            base_locator,
            format!("压缩包嵌套层级超过最大限制 ({MAX_ARCHIVE_DEPTH} 层)"),
        );
        return;
    }

    let mut archive = match ZipArchive::new(reader) {
        Ok(a) => a,
        Err(e) => {
            collector.push_skipped(base_locator, format!("ZIP 归档损坏或格式不支持: {e}"));
            return;
        }
    };

    // Collect entry names & indices first so we can sort entries in natural slice order.
    let mut ordered_indices: Vec<(usize, String)> = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        if let Some(name) = archive.name_for_index(i) {
            ordered_indices.push((i, name.to_string()));
        }
    }
    ordered_indices.sort_by(|a, b| {
        let na = display_name_from_locator(&a.1);
        let nb = display_name_from_locator(&b.1);
        natural_slice_cmp(&na, &nb).then_with(|| a.1.cmp(&b.1))
    });

    for (idx, raw_name) in ordered_indices {
        if collector.is_full() {
            collector.truncated_by_limit = true;
            return;
        }

        if raw_name.ends_with('/') || raw_name.ends_with('\\') {
            continue;
        }

        let normalized_name = match normalize_archive_entry_path(&raw_name) {
            Ok(n) => n,
            Err(reason) => {
                collector.push_skipped(format!("{base_locator}{VIRTUAL_PATH_SEP}{raw_name}"), reason);
                continue;
            }
        };

        if let Some(reason) = should_skip_junk_path(&normalized_name) {
            // Silently ignore macOS archive junk like __MACOSX / .DS_Store to reduce noise?
            // Still record non-directory skipped items so user gets an accurate summary count.
            collector.push_skipped(&normalized_name, reason);
            continue;
        }

        let mut entry = match archive.by_index(idx) {
            Ok(e) => e,
            Err(e) => {
                let msg = format!("{e}");
                let friendly = if msg.to_ascii_lowercase().contains("password")
                    || msg.to_ascii_lowercase().contains("encrypt")
                {
                    "条目已加密（暂不支持带密码解压）".to_string()
                } else {
                    format!("条目读取失败: {msg}")
                };
                collector.push_skipped(&normalized_name, friendly);
                continue;
            }
        };

        if entry.is_dir() {
            continue;
        }

        let entry_uncompressed = entry.size();
        let entry_compressed = entry.compressed_size();
        if entry_uncompressed == 0 && entry_compressed == 0 {
            collector.push_skipped(&normalized_name, "空文件");
            continue;
        }

        let entry_locator = join_virtual_locator(base_locator, &normalized_name);
        let leaf_name = display_name_from_locator(&normalized_name);
        let kind = detect_container_kind_by_name(&leaf_name);

        match kind {
            ContainerKind::Zip => {
                if depth >= MAX_ARCHIVE_DEPTH {
                    collector.push_skipped(
                        &normalized_name,
                        format!("嵌套压缩包超过最大深度 ({MAX_ARCHIVE_DEPTH} 层)"),
                    );
                    continue;
                }
                if entry_uncompressed > MAX_NESTED_ZIP_RAM_BYTES {
                    collector.push_skipped(
                        &normalized_name,
                        format!(
                            "嵌套 ZIP 超过内存流式上限 ({} MB)",
                            MAX_NESTED_ZIP_RAM_BYTES / (1024 * 1024)
                        ),
                    );
                    continue;
                }
                let mut nested_bytes = Vec::new();
                let mut limited = entry.take(MAX_NESTED_ZIP_RAM_BYTES + 1);
                if let Err(e) = limited.read_to_end(&mut nested_bytes) {
                    collector.push_skipped(&normalized_name, format!("读取嵌套 ZIP 失败: {e}"));
                    continue;
                }
                if nested_bytes.len() as u64 > MAX_NESTED_ZIP_RAM_BYTES {
                    collector.push_skipped(&normalized_name, "嵌套 ZIP 超过安全内存上限");
                    continue;
                }
                let mut next_chain = chain.to_vec();
                next_chain.push("zip");
                resolve_zip_reader(
                    Cursor::new(nested_bytes),
                    &entry_locator,
                    group,
                    &next_chain,
                    depth + 1,
                    collector,
                );
            }
            ContainerKind::Tar => {
                let mut next_chain = chain.to_vec();
                next_chain.push("tar");
                resolve_tar_reader(&mut entry, &entry_locator, group, &next_chain, depth + 1, collector);
            }
            ContainerKind::TarGz => {
                let mut next_chain = chain.to_vec();
                next_chain.push("tar.gz");
                let mut gz = MultiGzDecoder::new(BufReader::new(entry));
                resolve_tar_reader(&mut gz, &entry_locator, group, &next_chain, depth + 1, collector);
            }
            ContainerKind::Gzip => {
                collector.push_entry(ResolvedLogEntry {
                    locator: entry_locator,
                    display_name: leaf_name.clone(),
                    raw_entry_name: normalized_name,
                    group_id: Some(group.id.clone()),
                    group_name: Some(group.name.clone()),
                    group_kind: Some(group.kind.clone()),
                    compression: push_compression_tag(chain, Some("gz")),
                    source_size_bytes: entry_uncompressed.max(entry_compressed),
                });
            }
            ContainerKind::Plain => {
                if !is_known_text_log_name(&leaf_name) {
                    match sniff_reader_is_binary(&mut entry) {
                        Ok(true) => {
                            collector.push_skipped(&normalized_name, "疑似二进制文件");
                            continue;
                        }
                        Err(e) => {
                            collector.push_skipped(&normalized_name, format!("条目读取失败: {e}"));
                            continue;
                        }
                        Ok(false) => {}
                    }
                }
                collector.push_entry(ResolvedLogEntry {
                    locator: entry_locator,
                    display_name: leaf_name.clone(),
                    raw_entry_name: normalized_name,
                    group_id: Some(group.id.clone()),
                    group_name: Some(group.name.clone()),
                    group_kind: Some(group.kind.clone()),
                    compression: push_compression_tag(chain, None),
                    source_size_bytes: entry_uncompressed,
                });
            }
        }
    }
}

fn resolve_tar_reader(
    reader: &mut dyn Read,
    base_locator: &str,
    group: &GroupContext,
    chain: &[&str],
    depth: usize,
    collector: &mut ResolveCollector,
) {
    if depth > MAX_ARCHIVE_DEPTH {
        collector.push_skipped(
            base_locator,
            format!("归档嵌套层级超过最大限制 ({MAX_ARCHIVE_DEPTH} 层)"),
        );
        return;
    }

    let mut archive = tar::Archive::new(reader);
    let entries_iter = match archive.entries() {
        Ok(it) => it,
        Err(e) => {
            collector.push_skipped(base_locator, format!("TAR 归档读取失败: {e}"));
            return;
        }
    };

    let start_entry_idx = collector.entries.len();

    for item in entries_iter {
        if collector.is_full() {
            collector.truncated_by_limit = true;
            break;
        }
        let mut entry = match item {
            Ok(e) => e,
            Err(e) => {
                collector.push_skipped(base_locator, format!("TAR 条目损坏，已停止后续展开: {e}"));
                break;
            }
        };

        if !entry.header().entry_type().is_file() {
            continue;
        }

        let raw_name = match entry.path() {
            Ok(p) => p.to_string_lossy().into_owned(),
            Err(e) => {
                collector.push_skipped(base_locator, format!("无法解析 TAR 条目名称: {e}"));
                continue;
            }
        };

        let normalized_name = match normalize_archive_entry_path(&raw_name) {
            Ok(n) => n,
            Err(reason) => {
                collector.push_skipped(&raw_name, reason);
                continue;
            }
        };

        if let Some(reason) = should_skip_junk_path(&normalized_name) {
            collector.push_skipped(&normalized_name, reason);
            continue;
        }

        let entry_size = entry.size();
        if entry_size == 0 {
            collector.push_skipped(&normalized_name, "空文件");
            continue;
        }

        let entry_locator = join_virtual_locator(base_locator, &normalized_name);
        let leaf_name = display_name_from_locator(&normalized_name);
        let kind = detect_container_kind_by_name(&leaf_name);

        match kind {
            ContainerKind::Zip => {
                if depth >= MAX_ARCHIVE_DEPTH {
                    collector.push_skipped(
                        &normalized_name,
                        format!("嵌套压缩包超过最大深度 ({MAX_ARCHIVE_DEPTH} 层)"),
                    );
                    continue;
                }
                if entry_size > MAX_NESTED_ZIP_RAM_BYTES {
                    collector.push_skipped(&normalized_name, "嵌套 ZIP 超过安全内存上限");
                    continue;
                }
                let mut nested_bytes = Vec::new();
                if let Err(e) = entry
                    .take(MAX_NESTED_ZIP_RAM_BYTES + 1)
                    .read_to_end(&mut nested_bytes)
                {
                    collector.push_skipped(&normalized_name, format!("读取嵌套 ZIP 失败: {e}"));
                    continue;
                }
                if nested_bytes.len() as u64 > MAX_NESTED_ZIP_RAM_BYTES {
                    collector.push_skipped(&normalized_name, "嵌套 ZIP 超过安全内存上限");
                    continue;
                }
                let mut next_chain = chain.to_vec();
                next_chain.push("zip");
                resolve_zip_reader(
                    Cursor::new(nested_bytes),
                    &entry_locator,
                    group,
                    &next_chain,
                    depth + 1,
                    collector,
                );
            }
            ContainerKind::Tar => {
                let mut next_chain = chain.to_vec();
                next_chain.push("tar");
                resolve_tar_reader(&mut entry, &entry_locator, group, &next_chain, depth + 1, collector);
            }
            ContainerKind::TarGz => {
                let mut next_chain = chain.to_vec();
                next_chain.push("tar.gz");
                let mut gz = MultiGzDecoder::new(BufReader::new(entry));
                resolve_tar_reader(&mut gz, &entry_locator, group, &next_chain, depth + 1, collector);
            }
            ContainerKind::Gzip => {
                collector.push_entry(ResolvedLogEntry {
                    locator: entry_locator,
                    display_name: leaf_name.clone(),
                    raw_entry_name: normalized_name,
                    group_id: Some(group.id.clone()),
                    group_name: Some(group.name.clone()),
                    group_kind: Some(group.kind.clone()),
                    compression: push_compression_tag(chain, Some("gz")),
                    source_size_bytes: entry_size,
                });
            }
            ContainerKind::Plain => {
                if !is_known_text_log_name(&leaf_name) {
                    match sniff_reader_is_binary(&mut entry) {
                        Ok(true) => {
                            collector.push_skipped(&normalized_name, "疑似二进制文件");
                            continue;
                        }
                        Err(e) => {
                            collector.push_skipped(&normalized_name, format!("条目读取失败: {e}"));
                            continue;
                        }
                        Ok(false) => {}
                    }
                }
                collector.push_entry(ResolvedLogEntry {
                    locator: entry_locator,
                    display_name: leaf_name.clone(),
                    raw_entry_name: normalized_name,
                    group_id: Some(group.id.clone()),
                    group_name: Some(group.name.clone()),
                    group_kind: Some(group.kind.clone()),
                    compression: push_compression_tag(chain, None),
                    source_size_bytes: entry_size,
                });
            }
        }
    }

    // Sort newly added TAR entries in natural slice order.
    if collector.entries.len() > start_entry_idx {
        collector.entries[start_entry_idx..].sort_by(|a, b| {
            natural_slice_cmp(&a.display_name, &b.display_name)
                .then_with(|| a.raw_entry_name.cmp(&b.raw_entry_name))
        });
    }
}

/// Fault-tolerant streaming reader wrapper:
/// - Handles truncated/corrupted gzip tails gracefully if valid bytes have already been emitted.
/// - Enforces a hard uncompressed byte limit to defend against zip/gzip bombs.
struct SafeStreamReader<R: Read> {
    inner: R,
    bytes_emitted: u64,
    max_bytes: u64,
    tolerate_eof_corruption: bool,
    finished: bool,
    warning: Rc<RefCell<Option<String>>>,
}

impl<R: Read> SafeStreamReader<R> {
    fn new(
        inner: R,
        max_bytes: u64,
        tolerate_eof_corruption: bool,
        warning: Rc<RefCell<Option<String>>>,
    ) -> Self {
        Self {
            inner,
            bytes_emitted: 0,
            max_bytes,
            tolerate_eof_corruption,
            finished: false,
            warning,
        }
    }
}

impl<R: Read> Read for SafeStreamReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.finished || buf.is_empty() {
            return Ok(0);
        }
        let remaining = self.max_bytes.saturating_sub(self.bytes_emitted);
        if remaining == 0 {
            self.finished = true;
            *self.warning.borrow_mut() = Some(format!(
                "解压流已达安全上限 ({} GB)，为防压缩炸弹已自动截断保护",
                self.max_bytes / (1024 * 1024 * 1024)
            ));
            return Ok(0);
        }
        let allowed = (buf.len() as u64).min(remaining) as usize;
        match self.inner.read(&mut buf[..allowed]) {
            Ok(0) => {
                self.finished = true;
                Ok(0)
            }
            Ok(n) => {
                self.bytes_emitted = self.bytes_emitted.saturating_add(n as u64);
                Ok(n)
            }
            Err(e)
                if self.tolerate_eof_corruption
                    && self.bytes_emitted > 0
                    && matches!(
                        e.kind(),
                        ErrorKind::UnexpectedEof
                            | ErrorKind::InvalidData
                            | ErrorKind::InvalidInput
                    ) =>
            {
                self.finished = true;
                *self.warning.borrow_mut() = Some(
                    "检测到压缩流尾部截断或校验异常，已自动保留截断前的全部有效日志".to_string(),
                );
                Ok(0)
            }
            Err(e) => Err(e),
        }
    }
}

/// Opens any plain file, `.gz`, `.zip!/entry`, `.zip!/entry.log.gz`, `.zip!/inner.zip!/entry.log.gz`,
/// `.tar.gz!/entry`, etc. as a zero-temp-file streaming `Read`er and invokes `f`.
/// Returns `(result, optional_truncation_warning)`.
pub fn with_log_reader<F, T>(locator: &str, f: F) -> Result<(T, Option<String>), String>
where
    F: FnOnce(&mut dyn Read, &LogStreamMeta) -> Result<T, String>,
{
    let (host_path, segments) = parse_virtual_locator(locator)?;
    let host_file = File::open(&host_path)
        .map_err(|e| format!("无法打开日志文件 {}: {e}", host_path.display()))?;
    let host_size = host_file.metadata().map(|m| m.len()).unwrap_or(0);
    let display_name = display_name_from_locator(locator);
    let warning: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

    if segments.is_empty() {
        let kind = detect_disk_file_container_kind(&host_path);
        match kind {
            ContainerKind::Plain => {
                let meta = LogStreamMeta {
                    display_name,
                    compressed_size_bytes: None,
                    estimated_total_bytes: host_size,
                    is_compressed: false,
                };
                let mut reader = host_file;
                let res = f(&mut reader, &meta)?;
                return Ok((res, None));
            }
            ContainerKind::Gzip => {
                let meta = LogStreamMeta {
                    display_name,
                    compressed_size_bytes: Some(host_size),
                    estimated_total_bytes: host_size,
                    is_compressed: true,
                };
                let gz = MultiGzDecoder::new(BufReader::new(host_file));
                let mut safe = SafeStreamReader::new(
                    gz,
                    MAX_UNCOMPRESSED_STREAM_BYTES,
                    true,
                    Rc::clone(&warning),
                );
                let res = f(&mut safe, &meta)?;
                let warn = warning.borrow_mut().take();
                return Ok((res, warn));
            }
            ContainerKind::Zip | ContainerKind::Tar | ContainerKind::TarGz => {
                return Err(format!(
                    "归档文件 {} 需要先展开内部条目后再读取",
                    host_path.display()
                ));
            }
        }
    }

    if segments.len() > MAX_ARCHIVE_DEPTH {
        return Err(format!("压缩包嵌套层级超过最大限制 ({MAX_ARCHIVE_DEPTH} 层)"));
    }

    let host_kind = detect_disk_file_container_kind(&host_path);
    let mut boxed_f: Option<F> = Some(f);
    let res = match host_kind {
        ContainerKind::Zip => open_from_zip(
            host_file,
            &segments,
            &display_name,
            host_size,
            Rc::clone(&warning),
            &mut |r, m| (boxed_f.take().unwrap())(r, m),
        )?,
        ContainerKind::Tar => {
            let mut reader = BufReader::new(host_file);
            open_from_tar(
                &mut reader,
                &segments,
                &display_name,
                host_size,
                Rc::clone(&warning),
                &mut |r, m| (boxed_f.take().unwrap())(r, m),
            )?
        }
        ContainerKind::TarGz => {
            let mut gz = MultiGzDecoder::new(BufReader::new(host_file));
            open_from_tar(
                &mut gz,
                &segments,
                &display_name,
                host_size,
                Rc::clone(&warning),
                &mut |r, m| (boxed_f.take().unwrap())(r, m),
            )?
        }
        _ => {
            return Err(format!(
                "宿主机文件 {} 不是受支持的归档容器",
                host_path.display()
            ));
        }
    };

    let warn = warning.borrow_mut().take();
    Ok((res, warn))
}

fn find_zip_entry_index<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    target: &str,
) -> Option<usize> {
    for i in 0..archive.len() {
        if let Some(name) = archive.name_for_index(i) {
            if let Ok(norm) = normalize_archive_entry_path(name) {
                if norm == target {
                    return Some(i);
                }
            }
        }
    }
    None
}

fn open_from_zip<R, T>(
    reader: R,
    segments: &[String],
    display_name: &str,
    compressed_hint: u64,
    warning: Rc<RefCell<Option<String>>>,
    f: &mut dyn FnMut(&mut dyn Read, &LogStreamMeta) -> Result<T, String>,
) -> Result<T, String>
where
    R: Read + Seek,
{
    let mut archive =
        ZipArchive::new(reader).map_err(|e| format!("无法打开 ZIP 归档: {e}"))?;
    let target = &segments[0];
    let idx = find_zip_entry_index(&mut archive, target)
        .ok_or_else(|| format!("在 ZIP 归档中找不到条目: {target}"))?;

    let mut entry = archive
        .by_index(idx)
        .map_err(|e| format!("无法读取 ZIP 条目 {target}: {e}"))?;
    let entry_uncompressed = entry.size();
    let entry_compressed = entry.compressed_size();

    if segments.len() == 1 {
        let leaf_kind = detect_container_kind_by_name(target);
        match leaf_kind {
            ContainerKind::Gzip => {
                let meta = LogStreamMeta {
                    display_name: display_name.to_string(),
                    compressed_size_bytes: Some(entry_compressed.max(1)),
                    estimated_total_bytes: entry_uncompressed.max(entry_compressed),
                    is_compressed: true,
                };
                let gz = MultiGzDecoder::new(BufReader::new(entry));
                let mut safe = SafeStreamReader::new(
                    gz,
                    MAX_UNCOMPRESSED_STREAM_BYTES,
                    true,
                    Rc::clone(&warning),
                );
                f(&mut safe, &meta)
            }
            _ => {
                let meta = LogStreamMeta {
                    display_name: display_name.to_string(),
                    compressed_size_bytes: Some(entry_compressed),
                    estimated_total_bytes: entry_uncompressed.max(compressed_hint.min(entry_uncompressed)),
                    is_compressed: true,
                };
                let mut safe = SafeStreamReader::new(
                    entry,
                    MAX_UNCOMPRESSED_STREAM_BYTES,
                    false,
                    Rc::clone(&warning),
                );
                f(&mut safe, &meta)
            }
        }
    } else {
        let inner_kind = detect_container_kind_by_name(target);
        let rest = &segments[1..];
        match inner_kind {
            ContainerKind::Zip => {
                if entry_uncompressed > MAX_NESTED_ZIP_RAM_BYTES {
                    return Err("嵌套 ZIP 超过安全内存限制".to_string());
                }
                let mut buf = Vec::new();
                entry
                    .take(MAX_NESTED_ZIP_RAM_BYTES + 1)
                    .read_to_end(&mut buf)
                    .map_err(|e| format!("读取嵌套 ZIP 条目 {target} 失败: {e}"))?;
                if buf.len() as u64 > MAX_NESTED_ZIP_RAM_BYTES {
                    return Err("嵌套 ZIP 超过安全内存限制".to_string());
                }
                open_from_zip(
                    Cursor::new(buf),
                    rest,
                    display_name,
                    entry_compressed,
                    warning,
                    f,
                )
            }
            ContainerKind::Tar => {
                open_from_tar(&mut entry, rest, display_name, entry_compressed, warning, f)
            }
            ContainerKind::TarGz => {
                let mut gz = MultiGzDecoder::new(BufReader::new(entry));
                open_from_tar(&mut gz, rest, display_name, entry_compressed, warning, f)
            }
            _ => Err(format!("不支持的嵌套容器条目: {target}")),
        }
    }
}

fn open_from_tar<T>(
    reader: &mut dyn Read,
    segments: &[String],
    display_name: &str,
    compressed_hint: u64,
    warning: Rc<RefCell<Option<String>>>,
    f: &mut dyn FnMut(&mut dyn Read, &LogStreamMeta) -> Result<T, String>,
) -> Result<T, String> {
    let mut archive = tar::Archive::new(reader);
    let target = &segments[0];
    let entries = archive
        .entries()
        .map_err(|e| format!("读取 TAR 归档失败: {e}"))?;

    for item in entries {
        let mut entry = item.map_err(|e| format!("读取 TAR 条目失败: {e}"))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let Ok(path) = entry.path() else {
            continue;
        };
        let Ok(norm) = normalize_archive_entry_path(&path.to_string_lossy()) else {
            continue;
        };
        if norm != *target {
            continue;
        }

        let entry_size = entry.size();
        if segments.len() == 1 {
            let leaf_kind = detect_container_kind_by_name(target);
            match leaf_kind {
                ContainerKind::Gzip => {
                    let meta = LogStreamMeta {
                        display_name: display_name.to_string(),
                        compressed_size_bytes: Some(entry_size),
                        estimated_total_bytes: entry_size,
                        is_compressed: true,
                    };
                    let gz = MultiGzDecoder::new(BufReader::new(entry));
                    let mut safe = SafeStreamReader::new(
                        gz,
                        MAX_UNCOMPRESSED_STREAM_BYTES,
                        true,
                        Rc::clone(&warning),
                    );
                    return f(&mut safe, &meta);
                }
                _ => {
                    let meta = LogStreamMeta {
                        display_name: display_name.to_string(),
                        compressed_size_bytes: Some(compressed_hint),
                        estimated_total_bytes: entry_size,
                        is_compressed: true,
                    };
                    let mut safe = SafeStreamReader::new(
                        entry,
                        MAX_UNCOMPRESSED_STREAM_BYTES,
                        false,
                        Rc::clone(&warning),
                    );
                    return f(&mut safe, &meta);
                }
            }
        } else {
            let inner_kind = detect_container_kind_by_name(target);
            let rest = &segments[1..];
            match inner_kind {
                ContainerKind::Zip => {
                    if entry_size > MAX_NESTED_ZIP_RAM_BYTES {
                        return Err("嵌套 ZIP 超过安全内存限制".to_string());
                    }
                    let mut buf = Vec::new();
                    entry
                        .take(MAX_NESTED_ZIP_RAM_BYTES + 1)
                        .read_to_end(&mut buf)
                        .map_err(|e| format!("读取嵌套 ZIP 条目 {target} 失败: {e}"))?;
                    if buf.len() as u64 > MAX_NESTED_ZIP_RAM_BYTES {
                        return Err("嵌套 ZIP 超过安全内存限制".to_string());
                    }
                    return open_from_zip(
                        Cursor::new(buf),
                        rest,
                        display_name,
                        entry_size,
                        warning,
                        f,
                    );
                }
                ContainerKind::Tar => {
                    return open_from_tar(&mut entry, rest, display_name, entry_size, warning, f);
                }
                ContainerKind::TarGz => {
                    let mut gz = MultiGzDecoder::new(BufReader::new(entry));
                    return open_from_tar(&mut gz, rest, display_name, entry_size, warning, f);
                }
                _ => return Err(format!("不支持的嵌套容器条目: {target}")),
            }
        }
    }

    Err(format!("在 TAR 归档中找不到条目: {target}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn gzip_bytes(data: &[u8]) -> Vec<u8> {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(data).unwrap();
        enc.finish().unwrap()
    }

    fn make_temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "logpilot_source_test_{}_{}_{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn natural_slice_sort_orders_rolling_logs_chronologically() {
        let mut names = vec![
            "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-10.log.gz",
            "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-2.log.gz",
            "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-1.log.gz",
            "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121616-9.log.gz",
        ];
        names.sort_by(|a, b| natural_slice_cmp(a, b));
        assert_eq!(
            names,
            vec![
                "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121616-9.log.gz",
                "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-1.log.gz",
                "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-2.log.gz",
                "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-10.log.gz",
            ]
        );
    }

    #[test]
    fn resolves_and_streams_zip_containing_nested_log_gz_slices() {
        let dir = make_temp_dir("zip_gz");
        let zip_path = dir.join("root@192.168.224.102-2 (2).zip");

        let gz1 = gzip_bytes(
            b"\xEF\xBB\xBF2026-12-16 17:01:00.100 INFO slice-1 hello\r\n2026-12-16 17:01:01.000 ERROR boom1\r\n",
        );
        let gz2 = gzip_bytes(
            b"2026-12-16 17:30:00.100 INFO slice-2 hello\n2026-12-16 17:30:01.000 ERROR boom2\n",
        );
        let gz10 = gzip_bytes(b"2026-12-16 17:59:00.100 INFO slice-10 end\n");

        {
            let file = File::create(&zip_path).unwrap();
            let mut zw = ZipWriter::new(file);
            let opts = SimpleFileOptions::default();

            zw.start_file(
                "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-10.log.gz",
                opts,
            )
            .unwrap();
            zw.write_all(&gz10).unwrap();

            zw.start_file(
                "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-2.log.gz",
                opts,
            )
            .unwrap();
            zw.write_all(&gz2).unwrap();

            zw.start_file(
                "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-1.log.gz",
                opts,
            )
            .unwrap();
            zw.write_all(&gz1).unwrap();

            // macOS junk & binary should be skipped
            zw.start_file("__MACOSX/._junk.log.gz", opts).unwrap();
            zw.write_all(b"junk").unwrap();
            zw.start_file("screenshot.png", opts).unwrap();
            zw.write_all(&[0x89, b'P', b'N', b'G', 0x00, 0x01]).unwrap();

            zw.finish().unwrap();
        }

        let resolved =
            resolve_log_inputs(&[zip_path.to_string_lossy().into_owned()]).unwrap();
        assert_eq!(resolved.entries.len(), 3);
        assert!(resolved.skipped.len() >= 2);
        assert_eq!(
            resolved.entries[0].display_name,
            "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-1.log.gz"
        );
        assert_eq!(
            resolved.entries[1].display_name,
            "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-2.log.gz"
        );
        assert_eq!(
            resolved.entries[2].display_name,
            "expense-reimburse-assembly-server-7cd84c6458-khplq-2026121617-10.log.gz"
        );
        assert_eq!(resolved.entries[0].compression.as_deref(), Some("zip+gz"));
        assert_eq!(
            resolved.entries[0].group_name.as_deref(),
            Some("root@192.168.224.102-2 (2).zip")
        );

        let (text1, warn1) = with_log_reader(&resolved.entries[0].locator, |r, meta| {
            assert!(meta.is_compressed);
            let mut s = String::new();
            r.read_to_string(&mut s).map_err(|e| e.to_string())?;
            Ok(s)
        })
        .unwrap();
        assert!(warn1.is_none());
        assert!(text1.contains("slice-1 hello"));
        assert!(text1.contains("boom1"));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn resolves_nested_zip_inside_zip_and_tar_gz() {
        let dir = make_temp_dir("nested_zip_targz");

        // Build inner zip with a .log.gz
        let mut inner_zip_buf = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut inner_zip_buf);
            let opts = SimpleFileOptions::default();
            zw.start_file("nested/app-1.log.gz", opts).unwrap();
            zw.write_all(&gzip_bytes(b"2026-12-16 18:00:00 INFO from-nested-zip\n"))
                .unwrap();
            zw.finish().unwrap();
        }

        // Outer zip contains inner.zip
        let outer_zip_path = dir.join("outer.zip");
        {
            let f = File::create(&outer_zip_path).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            zw.start_file("inner.zip", opts).unwrap();
            zw.write_all(&inner_zip_buf.into_inner()).unwrap();
            zw.finish().unwrap();
        }

        // Build a .tar.gz containing a .log.gz
        let tgz_path = dir.join("bundle.tar.gz");
        {
            let f = File::create(&tgz_path).unwrap();
            let gz = GzEncoder::new(f, Compression::default());
            let mut tar_builder = tar::Builder::new(gz);
            let payload = gzip_bytes(b"2026-12-16 19:00:00 ERROR from-tgz\n");
            let mut header = tar::Header::new_gnu();
            header.set_size(payload.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar_builder
                .append_data(&mut header, "logs/service-1.log.gz", payload.as_slice())
                .unwrap();
            let gz = tar_builder.into_inner().unwrap();
            gz.finish().unwrap();
        }

        let resolved = resolve_log_inputs(&[
            outer_zip_path.to_string_lossy().into_owned(),
            tgz_path.to_string_lossy().into_owned(),
        ])
        .unwrap();
        assert_eq!(resolved.entries.len(), 2);

        let zip_entry = resolved
            .entries
            .iter()
            .find(|e| e.display_name == "app-1.log.gz")
            .unwrap();
        assert_eq!(zip_entry.compression.as_deref(), Some("zip+zip+gz"));
        let (zip_content, _) = with_log_reader(&zip_entry.locator, |r, _| {
            let mut s = String::new();
            r.read_to_string(&mut s).map_err(|e| e.to_string())?;
            Ok(s)
        })
        .unwrap();
        assert!(zip_content.contains("from-nested-zip"));

        let tgz_entry = resolved
            .entries
            .iter()
            .find(|e| e.display_name == "service-1.log.gz")
            .unwrap();
        assert_eq!(tgz_entry.compression.as_deref(), Some("tar.gz+gz"));
        let (tgz_content, _) = with_log_reader(&tgz_entry.locator, |r, _| {
            let mut s = String::new();
            r.read_to_string(&mut s).map_err(|e| e.to_string())?;
            Ok(s)
        })
        .unwrap();
        assert!(tgz_content.contains("from-tgz"));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn tolerates_truncated_gzip_tail_and_preserves_valid_lines() {
        let dir = make_temp_dir("trunc_gz");
        let gz_path = dir.join("crashed-pod.log.gz");

        let mut payload = String::new();
        for i in 1..=2000 {
            payload.push_str(&format!(
                "2026-12-16 17:00:{:02}.000 INFO line-{i} payload-data-for-compression-buffer\n",
                i % 60
            ));
        }
        let mut full_gz = gzip_bytes(payload.as_bytes());
        // Chop off the last 12 bytes to simulate mid-write container crash
        full_gz.truncate(full_gz.len() - 12);
        fs::write(&gz_path, &full_gz).unwrap();

        let (read_text, warning) =
            with_log_reader(&gz_path.to_string_lossy(), |r, _| {
                let mut s = String::new();
                r.read_to_string(&mut s).map_err(|e| e.to_string())?;
                Ok(s)
            })
            .unwrap();

        assert!(read_text.contains("line-1 "));
        assert!(read_text.lines().count() > 100);
        assert!(warning.is_some());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn resolves_folder_recursively_and_enforces_batch_limit() {
        let dir = make_temp_dir("folder_limit");
        let sub = dir.join("nested");
        fs::create_dir_all(&sub).unwrap();
        for i in 1..=5 {
            fs::write(
                sub.join(format!("app-{i}.log")),
                format!("2026-12-16 10:00:0{i} INFO ok\n"),
            )
            .unwrap();
        }
        fs::write(sub.join(".DS_Store"), b"mac").unwrap();

        let res =
            resolve_log_inputs_with_limit(&[dir.to_string_lossy().into_owned()], 3).unwrap();
        assert_eq!(res.entries.len(), 3);
        assert!(res.truncated_by_limit);
        assert_eq!(res.entries[0].display_name, "app-1.log");
        assert_eq!(res.entries[2].display_name, "app-3.log");
        assert_eq!(res.entries[0].group_kind.as_deref(), Some("dir"));

        let _ = fs::remove_dir_all(dir);
    }
}
