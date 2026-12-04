use crate::models::{AppConfig, DiagnosisCase, ProjectProfile};
use std::fs;
use std::path::{Path, PathBuf};

fn config_file(app_dir: &Path) -> PathBuf {
    app_dir.join("config.json")
}

fn cases_file(app_dir: &Path) -> PathBuf {
    app_dir.join("cases.json")
}

pub fn load_config(app_dir: &Path) -> AppConfig {
    let path = config_file(app_dir);
    if let Ok(content) = fs::read_to_string(path) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&content) {
            if cfg.projects.is_empty()
                && (!cfg.project_path.trim().is_empty() || !cfg.ddl_path.trim().is_empty())
            {
                let derived_name = Path::new(cfg.project_path.trim())
                    .file_name()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("默认项目")
                    .to_string();
                let id = "project_default".to_string();
                cfg.projects.push(ProjectProfile {
                    id: id.clone(),
                    name: derived_name,
                    project_path: cfg.project_path.clone(),
                    ddl_path: cfg.ddl_path.clone(),
                    package_prefix: cfg.package_prefix.clone(),
                });
                if cfg.active_project_id.trim().is_empty() {
                    cfg.active_project_id = "auto".to_string();
                }
            }
            return cfg;
        }
    }
    AppConfig::default()
}

pub fn save_config(app_dir: &Path, config: &AppConfig) -> Result<(), String> {
    fs::create_dir_all(app_dir).map_err(|e| format!("创建配置目录失败: {e}"))?;
    let json =
        serde_json::to_string_pretty(config).map_err(|e| format!("序列化配置失败: {e}"))?;
    fs::write(config_file(app_dir), json).map_err(|e| format!("写入配置失败: {e}"))
}

pub fn list_cases(app_dir: &Path) -> Vec<DiagnosisCase> {
    let path = cases_file(app_dir);
    if let Ok(content) = fs::read_to_string(path) {
        if let Ok(cases) = serde_json::from_str::<Vec<DiagnosisCase>>(&content) {
            return cases;
        }
    }
    Vec::new()
}

pub fn save_case(app_dir: &Path, case: DiagnosisCase) -> Result<Vec<DiagnosisCase>, String> {
    fs::create_dir_all(app_dir).map_err(|e| format!("创建案例目录失败: {e}"))?;
    let mut cases = list_cases(app_dir);
    if let Some(pos) = cases.iter().position(|c| c.id == case.id) {
        cases[pos] = case;
    } else {
        cases.insert(0, case);
    }
    let json =
        serde_json::to_string_pretty(&cases).map_err(|e| format!("序列化案例失败: {e}"))?;
    fs::write(cases_file(app_dir), json).map_err(|e| format!("写入案例库失败: {e}"))?;
    Ok(cases)
}

pub fn delete_case(app_dir: &Path, case_id: &str) -> Result<Vec<DiagnosisCase>, String> {
    let mut cases = list_cases(app_dir);
    cases.retain(|c| c.id != case_id);
    let json =
        serde_json::to_string_pretty(&cases).map_err(|e| format!("序列化案例失败: {e}"))?;
    fs::write(cases_file(app_dir), json).map_err(|e| format!("更新案例库失败: {e}"))?;
    Ok(cases)
}

pub fn find_related_cases(
    app_dir: &Path,
    fingerprint: &str,
    exception_type: &str,
) -> Vec<DiagnosisCase> {
    let short_exc = exception_type.rsplit('.').next().unwrap_or(exception_type);
    list_cases(app_dir)
        .into_iter()
        .filter(|c| {
            c.fingerprint == fingerprint
                || c.exception_type.contains(short_exc)
                || fingerprint.contains(&c.exception_type)
        })
        .take(3)
        .collect()
}
