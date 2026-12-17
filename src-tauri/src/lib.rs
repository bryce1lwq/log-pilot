mod code_locator;
mod ddl_matcher;
mod demo_data;
mod llm_client;
mod log_parser;
mod log_searcher;
mod log_source;
mod models;
mod sanitizer;
mod soft_error;
mod store;
mod updater;

use models::{
    AiSearchFilterResult, AppConfig, ChatMessage, DemoWorkspaceInfo, DiagnosisCase, ErrorCluster,
    ExportLogResult, FileLineTarget, LlmModelsResult, LlmTestResult, LogContextResult,
    LogScanResult, LogSearchResult, PreparedContext, ResolvedLogInputsResult, ScanProgressEvent,
    SoftErrorAnalysisSummary, StreamChunkEvent, TraceTimelineSummary, UpdateCheckResult,
};
use std::path::PathBuf;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

fn get_app_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|e| format!("获取应用数据目录失败: {e}"))
}

#[tauri::command]
fn load_config(app: AppHandle) -> Result<AppConfig, String> {
    let dir = get_app_dir(&app)?;
    Ok(store::load_config(&dir))
}

#[tauri::command]
fn save_config(app: AppHandle, config: AppConfig) -> Result<(), String> {
    let dir = get_app_dir(&app)?;
    store::save_config(&dir, &config)
}

#[tauri::command]
async fn resolve_log_inputs(paths: Vec<String>) -> Result<ResolvedLogInputsResult, String> {
    tokio::task::spawn_blocking(move || log_source::resolve_log_inputs(&paths))
        .await
        .map_err(|e| format!("解析导入文件列表任务异常终止: {e}"))?
}

#[tauri::command]
async fn scan_log_file(
    file_path: String,
    package_prefix: String,
    max_clusters: usize,
    on_progress: Channel<ScanProgressEvent>,
) -> Result<LogScanResult, String> {
    tokio::task::spawn_blocking(move || {
        let path = PathBuf::from(&file_path);
        log_parser::parse_log_file(&path, &package_prefix, max_clusters, |progress| {
            let _ = on_progress.send(progress);
        })
    })
    .await
    .map_err(|e| format!("日志解析任务异常终止: {e}"))?
}

#[tauri::command]
fn parse_pasted_log(
    raw_text: String,
    package_prefix: String,
    max_clusters: usize,
) -> LogScanResult {
    log_parser::parse_raw_text(&raw_text, &package_prefix, max_clusters)
}

fn normalize_file_paths(
    file_paths: Option<Vec<String>>,
    file_path: Option<String>,
) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(paths) = file_paths {
        for p in paths {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                out.push(PathBuf::from(trimmed));
            }
        }
    }
    if out.is_empty() {
        if let Some(single) = file_path {
            let trimmed = single.trim();
            if !trimmed.is_empty() {
                out.push(PathBuf::from(trimmed));
            }
        }
    }
    out
}

#[tauri::command]
async fn load_log_lines_by_numbers(
    file_path: Option<String>,
    file_targets: Option<Vec<FileLineTarget>>,
    raw_text: Option<String>,
    line_numbers: Vec<usize>,
    highlight_query: Option<String>,
    total_count: Option<usize>,
) -> Result<LogSearchResult, String> {
    tokio::task::spawn_blocking(move || {
        if let Some(targets) = file_targets.filter(|t| !t.is_empty()) {
            return log_searcher::load_lines_by_file_targets(
                &targets,
                highlight_query.as_deref(),
                total_count,
            );
        }
        let in_path = file_path
            .filter(|p| !p.trim().is_empty())
            .map(PathBuf::from);
        log_searcher::load_lines_by_numbers(
            in_path.as_deref(),
            raw_text.as_deref(),
            &line_numbers,
            highlight_query.as_deref(),
            total_count,
        )
    })
    .await
    .map_err(|e| format!("按行号加载日志失败: {e}"))?
}

#[tauri::command]
async fn export_log_lines_by_numbers(
    file_path: Option<String>,
    file_targets: Option<Vec<FileLineTarget>>,
    raw_text: Option<String>,
    line_numbers: Vec<usize>,
    context_radius: usize,
    output_path: String,
) -> Result<ExportLogResult, String> {
    tokio::task::spawn_blocking(move || {
        let out_path = PathBuf::from(output_path);
        if let Some(targets) = file_targets.filter(|t| !t.is_empty()) {
            return log_searcher::export_lines_by_file_targets(&targets, context_radius, &out_path);
        }
        let in_path = file_path
            .filter(|p| !p.trim().is_empty())
            .map(PathBuf::from);
        log_searcher::export_lines_by_numbers(
            in_path.as_deref(),
            raw_text.as_deref(),
            &line_numbers,
            context_radius,
            &out_path,
        )
    })
    .await
    .map_err(|e| format!("导出异常日志失败: {e}"))?
}

#[tauri::command]
async fn export_filtered_log(
    file_path: Option<String>,
    file_paths: Option<Vec<String>>,
    raw_text: Option<String>,
    query: String,
    case_sensitive: bool,
    use_regex: bool,
    level: Option<String>,
    exclude_query: Option<String>,
    time_start: Option<String>,
    time_end: Option<String>,
    context_radius: usize,
    output_path: String,
) -> Result<ExportLogResult, String> {
    tokio::task::spawn_blocking(move || {
        let opts = log_searcher::SearchFilterOptions {
            case_sensitive,
            use_regex,
            level,
            exclude_query,
            time_start,
            time_end,
            max_results: 2000,
        };
        let out_path = PathBuf::from(output_path);
        let paths = normalize_file_paths(file_paths, file_path);
        if paths.len() > 1 {
            return log_searcher::export_filtered_logs_multi(
                &paths,
                &query,
                &opts,
                context_radius,
                &out_path,
            );
        }
        let in_path = paths.into_iter().next();
        log_searcher::export_filtered_log(
            in_path.as_deref(),
            raw_text.as_deref(),
            &query,
            &opts,
            context_radius,
            &out_path,
        )
    })
    .await
    .map_err(|e| format!("导出日志任务异常终止: {e}"))?
}

#[tauri::command]
async fn export_log_snippet(
    text: String,
    output_path: String,
) -> Result<ExportLogResult, String> {
    tokio::task::spawn_blocking(move || {
        let out_path = PathBuf::from(output_path);
        log_searcher::export_text_snippet(&text, &out_path)
    })
    .await
    .map_err(|e| format!("导出日志片段失败: {e}"))?
}

#[tauri::command]
async fn prepare_diagnosis_context(
    app: AppHandle,
    cluster: ErrorCluster,
    config: AppConfig,
) -> Result<PreparedContext, String> {
    let app_dir = get_app_dir(&app)?;
    tokio::task::spawn_blocking(move || {
        let sanitized = sanitizer::sanitize_text(&cluster.raw_sample);
        let effective_projects = config.effective_projects();
        let (code_snippets, mut matched_projects) =
            code_locator::locate_code_for_projects(&effective_projects, &cluster.frames, 25);
        let (ddl_matches, ddl_projects) = ddl_matcher::match_ddls_for_projects(
            &effective_projects,
            &code_snippets,
            &sanitized.sanitized_text,
        );
        for name in ddl_projects {
            if !matched_projects.iter().any(|p| p == &name) {
                matched_projects.push(name);
            }
        }
        let related_cases =
            store::find_related_cases(&app_dir, &cluster.fingerprint, &cluster.exception_type);

        PreparedContext {
            sanitized,
            code_snippets,
            ddl_matches,
            related_cases,
            matched_projects,
        }
    })
    .await
    .map_err(|e| format!("上下文组装任务失败: {e}"))
}

#[tauri::command]
async fn search_log_keywords(
    file_path: Option<String>,
    file_paths: Option<Vec<String>>,
    raw_text: Option<String>,
    query: String,
    case_sensitive: bool,
    use_regex: bool,
    max_results: usize,
    level: Option<String>,
    exclude_query: Option<String>,
    time_start: Option<String>,
    time_end: Option<String>,
) -> Result<LogSearchResult, String> {
    tokio::task::spawn_blocking(move || {
        let opts = log_searcher::SearchFilterOptions {
            case_sensitive,
            use_regex,
            level,
            exclude_query,
            time_start,
            time_end,
            max_results,
        };
        let paths = normalize_file_paths(file_paths, file_path);
        if !paths.is_empty() {
            log_searcher::search_log_files(&paths, &query, &opts)
        } else if let Some(text) = raw_text {
            log_searcher::search_raw_text(&text, &query, &opts)
        } else {
            Err("请先导入日志文件或粘贴日志内容后再搜索".to_string())
        }
    })
    .await
    .map_err(|e| format!("日志检索任务异常终止: {e}"))?
}

#[tauri::command]
async fn read_log_context(
    file_path: Option<String>,
    raw_text: Option<String>,
    target_line: usize,
    before_lines: usize,
    after_lines: usize,
    query: Option<String>,
    case_sensitive: bool,
    use_regex: bool,
) -> Result<LogContextResult, String> {
    tokio::task::spawn_blocking(move || {
        if let Some(path_str) = file_path.filter(|p| !p.trim().is_empty()) {
            let path = PathBuf::from(path_str);
            log_searcher::read_file_context(
                &path,
                target_line,
                before_lines,
                after_lines,
                query.as_deref(),
                case_sensitive,
                use_regex,
            )
        } else if let Some(text) = raw_text {
            log_searcher::read_raw_text_context(
                &text,
                target_line,
                before_lines,
                after_lines,
                query.as_deref(),
                case_sensitive,
                use_regex,
            )
        } else {
            Err("当前没有可读取的日志来源".to_string())
        }
    })
    .await
    .map_err(|e| format!("读取日志上下文失败: {e}"))?
}

#[tauri::command]
fn get_default_prompt() -> String {
    llm_client::DEFAULT_SYSTEM_PROMPT.to_string()
}

#[tauri::command]
async fn list_llm_models(config: AppConfig) -> Result<LlmModelsResult, String> {
    llm_client::list_models(&config).await
}

#[tauri::command]
async fn test_llm_connection(config: AppConfig) -> Result<LlmTestResult, String> {
    llm_client::test_connection(&config).await
}

#[tauri::command]
async fn start_ai_diagnosis(
    cluster: ErrorCluster,
    context: PreparedContext,
    config: AppConfig,
    on_event: Channel<StreamChunkEvent>,
) -> Result<(), String> {
    let res = llm_client::stream_diagnose(&config, &cluster, &context, |evt| {
        let _ = on_event.send(evt);
    })
    .await;

    if let Err(err) = res {
        let _ = on_event.send(StreamChunkEvent::Error {
            message: err.clone(),
        });
        return Err(err);
    }
    Ok(())
}

#[tauri::command]
async fn start_diagnosis_followup(
    cluster: ErrorCluster,
    context: PreparedContext,
    history: Vec<ChatMessage>,
    question: String,
    config: AppConfig,
    on_event: Channel<StreamChunkEvent>,
) -> Result<(), String> {
    let res =
        llm_client::stream_diagnosis_followup(&config, &cluster, &context, &history, &question, |evt| {
            let _ = on_event.send(evt);
        })
        .await;

    if let Err(err) = res {
        let _ = on_event.send(StreamChunkEvent::Error {
            message: err.clone(),
        });
        return Err(err);
    }
    Ok(())
}

#[tauri::command]
async fn prepare_trace_timeline(
    file_path: Option<String>,
    file_paths: Option<Vec<String>>,
    raw_text: Option<String>,
    trace_id: String,
) -> Result<TraceTimelineSummary, String> {
    tokio::task::spawn_blocking(move || {
        let paths = normalize_file_paths(file_paths, file_path);
        log_searcher::extract_trace_timeline_multi(&paths, raw_text.as_deref(), &trace_id)
    })
    .await
    .map_err(|e| format!("抽取 TraceId 链路失败: {e}"))?
}

#[tauri::command]
async fn start_trace_ai_analysis(
    summary: TraceTimelineSummary,
    config: AppConfig,
    on_event: Channel<StreamChunkEvent>,
) -> Result<(), String> {
    let res = llm_client::stream_trace_analysis(&config, &summary, |evt| {
        let _ = on_event.send(evt);
    })
    .await;

    if let Err(err) = res {
        let _ = on_event.send(StreamChunkEvent::Error {
            message: err.clone(),
        });
        return Err(err);
    }
    Ok(())
}

#[tauri::command]
async fn generate_ai_search_filter(
    file_path: Option<String>,
    file_paths: Option<Vec<String>>,
    raw_text: Option<String>,
    natural_query: String,
    top_exceptions: Vec<String>,
    config: AppConfig,
) -> Result<AiSearchFilterResult, String> {
    let grounding = tokio::task::spawn_blocking(move || {
        let paths = normalize_file_paths(file_paths, file_path);
        log_searcher::extract_search_grounding_meta_multi(
            &paths,
            raw_text.as_deref(),
            &top_exceptions,
        )
    })
    .await
    .map_err(|e| format!("提取日志上下文元信息失败: {e}"))?;

    llm_client::generate_search_filter(&config, &natural_query, &grounding).await
}

#[tauri::command]
async fn start_global_ai_triage(
    scan_result: LogScanResult,
    config: AppConfig,
    on_event: Channel<StreamChunkEvent>,
) -> Result<(), String> {
    let res = llm_client::stream_global_triage(&config, &scan_result, |evt| {
        let _ = on_event.send(evt);
    })
    .await;

    if let Err(err) = res {
        let _ = on_event.send(StreamChunkEvent::Error {
            message: err.clone(),
        });
        return Err(err);
    }
    Ok(())
}

#[tauri::command]
fn prepare_soft_error_summary_from_clusters(
    scan_result: LogScanResult,
) -> SoftErrorAnalysisSummary {
    soft_error::build_summary_from_clusters(&scan_result)
}

#[tauri::command]
async fn start_soft_error_ai_summary(
    summary: SoftErrorAnalysisSummary,
    config: AppConfig,
    on_event: Channel<StreamChunkEvent>,
) -> Result<(), String> {
    let res = llm_client::stream_soft_error_summary(&config, &summary, |evt| {
        let _ = on_event.send(evt);
    })
    .await;

    if let Err(err) = res {
        let _ = on_event.send(StreamChunkEvent::Error {
            message: err.clone(),
        });
        return Err(err);
    }
    Ok(())
}

#[tauri::command]
fn list_cases(app: AppHandle) -> Result<Vec<DiagnosisCase>, String> {
    let dir = get_app_dir(&app)?;
    Ok(store::list_cases(&dir))
}

#[tauri::command]
fn save_case(app: AppHandle, case: DiagnosisCase) -> Result<Vec<DiagnosisCase>, String> {
    let dir = get_app_dir(&app)?;
    store::save_case(&dir, case)
}

#[tauri::command]
fn delete_case(app: AppHandle, case_id: String) -> Result<Vec<DiagnosisCase>, String> {
    let dir = get_app_dir(&app)?;
    store::delete_case(&dir, &case_id)
}

#[tauri::command]
async fn setup_demo_workspace(app: AppHandle) -> Result<DemoWorkspaceInfo, String> {
    let dir = get_app_dir(&app)?;
    tokio::task::spawn_blocking(move || demo_data::ensure_demo_workspace(&dir))
        .await
        .map_err(|e| format!("生成演示数据失败: {e}"))?
}

#[tauri::command]
fn get_app_version() -> String {
    updater::current_app_version()
}

#[tauri::command]
async fn check_app_updates() -> Result<UpdateCheckResult, String> {
    updater::check_github_updates().await
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    updater::open_external_url(&url)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let _ = app;
            #[cfg(target_os = "windows")]
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_decorations(false);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_config,
            save_config,
            resolve_log_inputs,
            scan_log_file,
            parse_pasted_log,
            search_log_keywords,
            load_log_lines_by_numbers,
            read_log_context,
            export_filtered_log,
            export_log_lines_by_numbers,
            export_log_snippet,
            prepare_diagnosis_context,
            get_default_prompt,
            list_llm_models,
            test_llm_connection,
            start_ai_diagnosis,
            start_diagnosis_followup,
            prepare_trace_timeline,
            start_trace_ai_analysis,
            generate_ai_search_filter,
            start_global_ai_triage,
            prepare_soft_error_summary_from_clusters,
            start_soft_error_ai_summary,
            list_cases,
            save_case,
            delete_case,
            setup_demo_workspace,
            get_app_version,
            check_app_updates,
            open_external_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
