use crate::models::{CodeSnippet, ProjectProfile, StackFrame};
use ignore::WalkBuilder;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

fn prefix_match_score(project: &ProjectProfile, frames: &[StackFrame]) -> usize {
    let prefixes: Vec<&str> = project
        .package_prefix
        .split(|c| c == ',' || c == ';' || c == '\n')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if prefixes.is_empty() {
        return 0;
    }
    frames
        .iter()
        .filter(|f| prefixes.iter().any(|p| f.class_name.starts_with(p)))
        .count()
}

pub fn locate_code_for_projects(
    projects: &[ProjectProfile],
    frames: &[StackFrame],
    context_radius: usize,
) -> (Vec<CodeSnippet>, Vec<String>) {
    if projects.is_empty() || frames.is_empty() {
        return (Vec::new(), Vec::new());
    }

    // Prioritize business frames first, then remaining frames
    let mut ordered_frames: Vec<&StackFrame> = frames.iter().filter(|f| f.is_business).collect();
    ordered_frames.extend(frames.iter().filter(|f| !f.is_business));

    // Order projects by package_prefix match score descending
    let mut scored_projects: Vec<(&ProjectProfile, usize)> = projects
        .iter()
        .filter(|p| !p.project_path.trim().is_empty() && Path::new(p.project_path.trim()).exists())
        .map(|p| (p, prefix_match_score(p, frames)))
        .collect();
    scored_projects.sort_by(|a, b| b.1.cmp(&a.1));

    let mut snippets = Vec::new();
    let mut matched_projects = Vec::new();
    let mut seen_keys = HashSet::new();
    let mut seen_roots = HashSet::new();

    for (project, _) in scored_projects {
        if snippets.len() >= 4 {
            break;
        }
        let root_str = project.project_path.trim();
        if !seen_roots.insert(root_str.to_string()) {
            continue;
        }
        let root = Path::new(root_str);
        let (java_index, xml_index) = build_file_index(root);
        let mut hit_this_project = false;

        for frame in &ordered_frames {
            if snippets.len() >= 4 {
                break;
            }
            let target_line = frame.line_number.unwrap_or(1);
            let dedup_key = format!("{}:{}", frame.class_name, target_line);
            if seen_keys.contains(&dedup_key) {
                continue;
            }

            if let Some(java_path) =
                resolve_java_file(&java_index, &frame.class_name, &frame.file_name)
            {
                if let Ok(content) = fs::read_to_string(&java_path) {
                    let (start_line, end_line, code) =
                        extract_line_window(&content, target_line, context_radius);

                    let (mapper_xml_path, mapper_xml_snippet) =
                        find_related_mapper_xml(&xml_index, &frame.class_name, &code);

                    seen_keys.insert(dedup_key);
                    hit_this_project = true;
                    snippets.push(CodeSnippet {
                        class_name: frame.class_name.clone(),
                        file_path: java_path.to_string_lossy().into_owned(),
                        target_line,
                        start_line,
                        end_line,
                        code,
                        mapper_xml_path,
                        mapper_xml_snippet,
                    });
                }
            }
        }

        if hit_this_project && !matched_projects.iter().any(|n| n == &project.name) {
            matched_projects.push(project.name.clone());
        }
    }

    (snippets, matched_projects)
}

#[allow(dead_code)]
pub fn locate_code_for_frames(
    project_root: &str,
    frames: &[StackFrame],
    context_radius: usize,
) -> Vec<CodeSnippet> {
    if project_root.trim().is_empty() || frames.is_empty() {
        return Vec::new();
    }
    let single = ProjectProfile {
        id: "single".to_string(),
        name: "default".to_string(),
        project_path: project_root.to_string(),
        ddl_path: String::new(),
        package_prefix: String::new(),
    };
    locate_code_for_projects(&[single], frames, context_radius).0
}

fn build_file_index(root: &Path) -> (HashMap<String, Vec<PathBuf>>, HashMap<String, PathBuf>) {
    let mut java_index: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut xml_index: HashMap<String, PathBuf> = HashMap::new();

    let walker = WalkBuilder::new(root)
        .hidden(true)
        .git_ignore(true)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            name != "target" && name != "node_modules" && name != ".git" && name != "build"
        })
        .build();

    for entry in walker.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };

        if ext == "java" {
            java_index
                .entry(file_name.to_string())
                .or_default()
                .push(path.to_path_buf());
        } else if ext == "xml"
            && (file_name.ends_with("Mapper.xml") || file_name.ends_with("Dao.xml"))
        {
            xml_index.insert(file_name.to_lowercase(), path.to_path_buf());
        }
    }

    (java_index, xml_index)
}

fn resolve_java_file(
    java_index: &HashMap<String, Vec<PathBuf>>,
    class_name: &str,
    file_name: &str,
) -> Option<PathBuf> {
    let candidates = java_index.get(file_name)?;
    if candidates.len() == 1 {
        return candidates.first().cloned();
    }

    let expected_suffix = class_name
        .split('$')
        .next()
        .unwrap_or(class_name)
        .replace('.', "/");

    candidates
        .iter()
        .find(|p| {
            let norm = p.to_string_lossy().replace('\\', "/");
            norm.contains(&expected_suffix)
        })
        .or_else(|| candidates.first())
        .cloned()
}

fn extract_line_window(content: &str, target_line: usize, radius: usize) -> (usize, usize, String) {
    let lines: Vec<&str> = content.lines().collect();
    if lines.is_empty() {
        return (1, 1, String::new());
    }
    let clamped_target = target_line.clamp(1, lines.len());
    let start_line = clamped_target.saturating_sub(radius).max(1);
    let end_line = (clamped_target + radius).min(lines.len());

    let mut out = String::new();
    for idx in start_line..=end_line {
        let marker = if idx == clamped_target { ">>>" } else { "   " };
        out.push_str(&format!("{marker} {:>4} | {}\n", idx, lines[idx - 1]));
    }
    (start_line, end_line, out)
}

fn find_related_mapper_xml(
    xml_index: &HashMap<String, PathBuf>,
    class_name: &str,
    code: &str,
) -> (Option<String>, Option<String>) {
    let simple_class = class_name
        .rsplit('.')
        .next()
        .unwrap_or(class_name)
        .split('$')
        .next()
        .unwrap_or(class_name);

    let base_stem = simple_class
        .trim_end_matches("ServiceImpl")
        .trim_end_matches("Service")
        .trim_end_matches("Controller")
        .trim_end_matches("Mapper")
        .trim_end_matches("Dao")
        .to_lowercase();

    let matched_xml = xml_index.iter().find(|(xml_name, _)| {
        (!base_stem.is_empty() && xml_name.contains(&base_stem))
            || code
                .to_lowercase()
                .contains(xml_name.trim_end_matches(".xml"))
    });

    if let Some((_, path)) = matched_xml {
        if let Ok(xml_text) = fs::read_to_string(path) {
            let truncated: String = xml_text.lines().take(80).collect::<Vec<_>>().join("\n");
            return (Some(path.to_string_lossy().into_owned()), Some(truncated));
        }
    }

    (None, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn locates_java_source_and_highlights_target_line() {
        let tmp = env::temp_dir().join("log_pilot_code_locator_test");
        let _ = fs::remove_dir_all(&tmp);
        let src_dir = tmp.join("src/main/java/com/bosssoft/expense/service");
        fs::create_dir_all(&src_dir).unwrap();

        let java_file = src_dir.join("ExpenseAuditService.java");
        fs::write(
            &java_file,
            "package com.bosssoft.expense.service;\n\npublic class ExpenseAuditService {\n    public void checkBudget() {\n        System.out.println(\"boom\");\n    }\n}\n",
        )
        .unwrap();

        let frame = StackFrame {
            class_name: "com.bosssoft.expense.service.ExpenseAuditService".to_string(),
            method_name: "checkBudget".to_string(),
            file_name: "ExpenseAuditService.java".to_string(),
            line_number: Some(5),
            raw_line: String::new(),
            is_business: true,
        };

        let snippets = locate_code_for_frames(tmp.to_str().unwrap(), &[frame], 2);
        assert_eq!(snippets.len(), 1);
        assert!(snippets[0].code.contains(">>>    5 |         System.out.println(\"boom\");"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
