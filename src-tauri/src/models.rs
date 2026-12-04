use serde::{Deserialize, Serialize};

fn default_theme() -> String {
    "dark".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub project_path: String,
    pub ddl_path: String,
    pub package_prefix: String,
    pub api_base_url: String,
    pub api_key: String,
    pub model_name: String,
    pub max_clusters: usize,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub custom_prompt: String,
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
