use crate::models::{CodeSnippet, DdlMatch, ProjectProfile};
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

static CREATE_TABLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?[`'\x22]?([a-zA-Z0-9_]+)[`'\x22]?\s*\(.*?\)\s*[^;]*;")
        .unwrap()
});

pub fn match_ddls_for_projects(
    projects: &[ProjectProfile],
    code_snippets: &[CodeSnippet],
    sanitized_stack: &str,
) -> (Vec<DdlMatch>, Vec<String>) {
    let mut results = Vec::new();
    let mut seen_tables = HashSet::new();
    let mut seen_paths = HashSet::new();
    let mut matched_projects = Vec::new();

    for project in projects {
        let path_str = project.ddl_path.trim();
        if path_str.is_empty() || !seen_paths.insert(path_str.to_string()) {
            continue;
        }
        let found = match_ddls(path_str, code_snippets, sanitized_stack);
        let mut hit_this_project = false;
        for item in found {
            let key = item.table_name.to_lowercase();
            if seen_tables.insert(key) {
                results.push(item);
                hit_this_project = true;
                if results.len() >= 5 {
                    break;
                }
            }
        }
        if hit_this_project && !matched_projects.iter().any(|n| n == &project.name) {
            matched_projects.push(project.name.clone());
        }
        if results.len() >= 5 {
            break;
        }
    }

    (results, matched_projects)
}

pub fn match_ddls(
    ddl_path: &str,
    code_snippets: &[CodeSnippet],
    sanitized_stack: &str,
) -> Vec<DdlMatch> {
    if ddl_path.trim().is_empty() {
        return Vec::new();
    }
    let path = Path::new(ddl_path);
    if !path.exists() {
        return Vec::new();
    }

    let sql_corpus = if path.is_file() {
        fs::read_to_string(path).unwrap_or_default()
    } else if path.is_dir() {
        let mut combined = String::new();
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("sql") {
                    if let Ok(text) = fs::read_to_string(&p) {
                        combined.push_str(&text);
                        combined.push('\n');
                    }
                }
            }
        }
        combined
    } else {
        return Vec::new();
    };

    if sql_corpus.trim().is_empty() {
        return Vec::new();
    }

    let mut search_haystack = sanitized_stack.to_lowercase();
    for snippet in code_snippets {
        search_haystack.push('\n');
        search_haystack.push_str(&snippet.class_name.to_lowercase());
        search_haystack.push('\n');
        search_haystack.push_str(&snippet.code.to_lowercase());
        if let Some(xml) = &snippet.mapper_xml_snippet {
            search_haystack.push('\n');
            search_haystack.push_str(&xml.to_lowercase());
        }
    }

    let mut matches = Vec::new();
    let mut seen = HashSet::new();

    for caps in CREATE_TABLE_RE.captures_iter(&sql_corpus) {
        let Some(table_match) = caps.get(1) else {
            continue;
        };
        let table_name = table_match.as_str().to_string();
        let lower_table = table_name.to_lowercase();

        if !seen.insert(lower_table.clone()) {
            continue;
        }

        // Match exact table name or camelCase stem (e.g. t_expense_bill -> expensebill / expense)
        let stripped = lower_table
            .trim_start_matches("t_")
            .trim_start_matches("tb_")
            .trim_start_matches("biz_");
        let compact = stripped.replace('_', "");

        let matched = search_haystack.contains(&lower_table)
            || (!compact.is_empty() && compact.len() >= 4 && search_haystack.contains(&compact))
            || stripped
                .split('_')
                .any(|token| token.len() >= 5 && search_haystack.contains(token));

        if matched {
            matches.push(DdlMatch {
                table_name,
                ddl: caps[0].trim().to_string(),
            });
            if matches.len() >= 5 {
                break;
            }
        }
    }

    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn matches_relevant_create_table_blocks() {
        let tmp = env::temp_dir().join("log_pilot_ddl_test.sql");
        let sql = r#"
CREATE TABLE `t_expense_bill` (
  `id` bigint NOT NULL,
  `dept_code` varchar(64) NOT NULL,
  `amount` decimal(18,2) NOT NULL,
  PRIMARY KEY (`id`)
);

CREATE TABLE `t_unrelated_log` (
  `id` bigint NOT NULL
);
"#;
        fs::write(&tmp, sql).unwrap();
        let res = match_ddls(
            tmp.to_str().unwrap(),
            &[],
            "SQLIntegrityConstraintViolationException: Column 'dept_code' cannot be null in t_expense_bill",
        );
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].table_name, "t_expense_bill");
        let _ = fs::remove_file(&tmp);
    }
}
