mod code_locator;
mod ddl_matcher;
mod demo_data;
mod llm_client;
mod log_parser;
mod models;
mod sanitizer;
mod store;

use models::{
    AppConfig, DemoWorkspaceInfo, DiagnosisCase, ErrorCluster, LlmModelsResult, LlmTestResult,
    LogScanResult, PreparedContext, ScanProgressEvent, StreamChunkEvent,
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

#[tauri::command]
async fn prepare_diagnosis_context(
    app: AppHandle,
    cluster: ErrorCluster,
    config: AppConfig,
) -> Result<PreparedContext, String> {
    let app_dir = get_app_dir(&app)?;
    tokio::task::spawn_blocking(move || {
        let sanitized = sanitizer::sanitize_text(&cluster.raw_sample);
        let code_snippets =
            code_locator::locate_code_for_frames(&config.project_path, &cluster.frames, 25);
        let ddl_matches =
            ddl_matcher::match_ddls(&config.ddl_path, &code_snippets, &sanitized.sanitized_text);
        let related_cases =
            store::find_related_cases(&app_dir, &cluster.fingerprint, &cluster.exception_type);

        PreparedContext {
            sanitized,
            code_snippets,
            ddl_matches,
            related_cases,
        }
    })
    .await
    .map_err(|e| format!("上下文组装任务失败: {e}"))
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
            scan_log_file,
            parse_pasted_log,
            prepare_diagnosis_context,
            get_default_prompt,
            list_llm_models,
            test_llm_connection,
            start_ai_diagnosis,
            list_cases,
            save_case,
            delete_case,
            setup_demo_workspace,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
