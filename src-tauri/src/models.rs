use serde::{Deserialize, Serialize};

fn default_theme() -> String {
    "dark".to_string()
}

fn default_active_project_id() -> String {
    "auto".to_string()
}

fn default_auto_check_update() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub project_path: String,
    #[serde(default)]
    pub ddl_path: String,
    #[serde(default)]
    pub package_prefix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default)]
    pub project_path: String,
    #[serde(default)]
    pub ddl_path: String,
    #[serde(default)]
    pub package_prefix: String,
    pub api_base_url: String,
    pub api_key: String,
    pub model_name: String,
    pub max_clusters: usize,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub custom_prompt: String,
    #[serde(default)]
    pub projects: Vec<ProjectProfile>,
    #[serde(default = "default_active_project_id")]
    pub active_project_id: String,
    #[serde(default = "default_auto_check_update")]
    pub auto_check_update: bool,
}

impl AppConfig {
    pub fn effective_projects(&self) -> Vec<ProjectProfile> {
        if !self.projects.is_empty() {
            let active = self.active_project_id.trim();
            if active.is_empty() || active == "auto" {
                return self.projects.clone();
            }
            if let Some(found) = self.projects.iter().find(|p| p.id == active) {
                return vec![found.clone()];
            }
            return self.projects.clone();
        }
        if !self.project_path.trim().is_empty()
            || !self.ddl_path.trim().is_empty()
            || !self.package_prefix.trim().is_empty()
        {
            return vec![ProjectProfile {
                id: "legacy_default".to_string(),
                name: "默认项目".to_string(),
                project_path: self.project_path.clone(),
                ddl_path: self.ddl_path.clone(),
                package_prefix: self.package_prefix.clone(),
            }];
        }
        Vec::new()
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            project_path: String::new(),
            ddl_path: String::new(),
            package_prefix: "com.bosssoft".to_string(),
            api_base_url: "https://api.deepseek.com/v1".to_string(),
            api_key: String::new(),
            model_name: "deepseek-chat".to_string(),
            max_clusters: 50,
            theme: default_theme(),
            custom_prompt: String::new(),
            projects: Vec::new(),
            active_project_id: default_active_project_id(),
            auto_check_update: default_auto_check_update(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StackFrame {
    pub class_name: String,
    pub method_name: String,
    pub file_name: String,
    pub line_number: Option<usize>,
    pub raw_line: String,
    pub is_business: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorCluster {
    pub id: String,
    pub fingerprint: String,
    pub exception_type: String,
    pub message: String,
    pub count: usize,
    pub first_seen: String,
    pub last_seen: String,
    pub sample_trace_id: Option<String>,
    pub business_frame: Option<StackFrame>,
    pub frames: Vec<StackFrame>,
    pub raw_sample: String,
    #[serde(default)]
    pub occurrence_lines: Vec<usize>,
    #[serde(default = "default_cluster_kind")]
    pub cluster_kind: String,
    #[serde(default)]
    pub log_level: String,
    #[serde(default)]
    pub biz_code: Option<String>,
    #[serde(default)]
    pub biz_msg: Option<String>,
    #[serde(default)]
    pub source_location: Option<String>,
}

fn default_cluster_kind() -> String {
    "stack_exception".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogScanResult {
    pub file_name: String,
    pub file_size_bytes: u64,
    pub total_lines: usize,
    pub elapsed_ms: u128,
    pub total_error_events: usize,
    pub clusters: Vec<ErrorCluster>,
    #[serde(default)]
    pub compressed_size_bytes: Option<u64>,
    #[serde(default)]
    pub first_timestamp: Option<String>,
    #[serde(default)]
    pub last_timestamp: Option<String>,
    #[serde(default)]
    pub truncated_warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedLogEntry {
    pub locator: String,
    pub display_name: String,
    pub raw_entry_name: String,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub group_name: Option<String>,
    #[serde(default)]
    pub group_kind: Option<String>,
    #[serde(default)]
    pub compression: Option<String>,
    pub source_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedLogEntry {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedLogInputsResult {
    pub entries: Vec<ResolvedLogEntry>,
    #[serde(default)]
    pub skipped: Vec<SkippedLogEntry>,
    #[serde(default)]
    pub truncated_by_limit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgressEvent {
    pub bytes_read: u64,
    pub total_bytes: u64,
    pub lines_scanned: usize,
    pub clusters_found: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SanitizeHit {
    pub rule_name: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SanitizeResult {
    pub sanitized_text: String,
    pub total_hits: usize,
    pub hits: Vec<SanitizeHit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeSnippet {
    pub class_name: String,
    pub file_path: String,
    pub target_line: usize,
    pub start_line: usize,
    pub end_line: usize,
    pub code: String,
    pub mapper_xml_path: Option<String>,
    pub mapper_xml_snippet: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DdlMatch {
    pub table_name: String,
    pub ddl: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosisCase {
    pub id: String,
    pub created_at: String,
    pub exception_type: String,
    pub fingerprint: String,
    pub summary: String,
    pub root_cause: String,
    pub verify_sql: String,
    pub reply_template: String,
    #[serde(default)]
    pub full_report: String,
    #[serde(default)]
    pub sanitized_stack: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlGuardReport {
    pub total_sql_blocks: usize,
    pub all_read_only: bool,
    pub blocked_statements: Vec<String>,
    pub safe_sqls: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedContext {
    pub sanitized: SanitizeResult,
    pub code_snippets: Vec<CodeSnippet>,
    pub ddl_matches: Vec<DdlMatch>,
    pub related_cases: Vec<DiagnosisCase>,
    #[serde(default)]
    pub matched_projects: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", content = "data", rename_all = "camelCase")]
pub enum StreamChunkEvent {
    Delta {
        content: String,
    },
    Done {
        #[serde(rename = "fullContent")]
        full_content: String,
        #[serde(rename = "sqlGuard")]
        sql_guard: SqlGuardReport,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoWorkspaceInfo {
    pub log_file_path: String,
    pub project_path: String,
    pub ddl_path: String,
    pub package_prefix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmTestResult {
    pub ok: bool,
    pub endpoint: String,
    pub model: String,
    pub latency_ms: u128,
    pub reply_preview: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmModelsResult {
    pub endpoint: String,
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightSpan {
    pub start: usize,
    pub end: usize,
    pub color_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogSearchMatch {
    pub line_number: usize,
    pub content: String,
    pub ranges: Vec<HighlightSpan>,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub timestamp: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileLineTarget {
    pub file_path: String,
    pub line_numbers: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogSearchResult {
    pub query: String,
    pub terms: Vec<String>,
    pub total_matches: usize,
    pub matched_lines: usize,
    pub truncated: bool,
    pub elapsed_ms: u128,
    pub matches: Vec<LogSearchMatch>,
    #[serde(default)]
    pub fair_quota_applied: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogContextLine {
    pub line_number: usize,
    pub content: String,
    pub is_target: bool,
    pub ranges: Vec<HighlightSpan>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogContextResult {
    pub target_line: usize,
    pub start_line: usize,
    pub end_line: usize,
    pub total_lines: usize,
    pub has_more_before: bool,
    pub has_more_after: bool,
    pub lines: Vec<LogContextLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportLogResult {
    pub output_path: String,
    pub exported_lines: usize,
    pub matched_lines: usize,
    pub file_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceTimelineSummary {
    pub trace_id: String,
    pub total_events: usize,
    pub error_events: usize,
    pub warn_events: usize,
    pub first_timestamp: String,
    pub last_timestamp: String,
    pub first_error_line: Option<usize>,
    #[serde(default)]
    pub first_error_file_path: Option<String>,
    #[serde(default)]
    pub involved_files: Vec<String>,
    pub sanitized_hits: usize,
    pub truncated: bool,
    pub timeline_preview: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchGroundingMeta {
    pub first_timestamp: Option<String>,
    pub last_timestamp: Option<String>,
    #[serde(default)]
    pub top_exceptions: Vec<String>,
    #[serde(default)]
    pub sample_headers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AiSearchFilterResult {
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub level: String,
    #[serde(default)]
    pub exclude_query: String,
    #[serde(default)]
    pub time_start: String,
    #[serde(default)]
    pub time_end: String,
    #[serde(default)]
    pub use_regex: bool,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default)]
    pub explanation: String,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub offline_fallback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftErrorGroupSummary {
    pub key: String,
    #[serde(default)]
    pub biz_code: Option<String>,
    pub biz_msg: String,
    #[serde(default)]
    pub source_location: Option<String>,
    #[serde(default)]
    pub log_level: String,
    pub count: usize,
    pub ratio: f64,
    pub first_seen: String,
    pub last_seen: String,
    #[serde(default)]
    pub sample_trace_ids: Vec<String>,
    #[serde(default)]
    pub sample_biz_keys: Vec<String>,
    #[serde(default)]
    pub sanitized_samples: Vec<String>,
    #[serde(default)]
    pub occurrence_lines: Vec<usize>,
    #[serde(default)]
    pub cluster_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoftErrorAnalysisSummary {
    pub scope_label: String,
    pub total_scanned_lines: usize,
    pub total_soft_errors: usize,
    pub unique_groups: usize,
    pub unique_biz_codes: usize,
    pub first_timestamp: String,
    pub last_timestamp: String,
    pub sanitized_hits: usize,
    pub truncated: bool,
    pub groups: Vec<SoftErrorGroupSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseNoteItem {
    pub version: String,
    pub tag_name: String,
    pub name: String,
    pub body: String,
    pub html_url: String,
    pub published_at: String,
    pub prerelease: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub has_update: bool,
    pub release_url: String,
    pub published_at: Option<String>,
    pub release_notes: Option<String>,
    pub recent_releases: Vec<ReleaseNoteItem>,
    pub status_message: String,
}
