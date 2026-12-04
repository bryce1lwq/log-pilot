use crate::models::{SanitizeHit, SanitizeResult};
use regex::Regex;
use std::sync::LazyLock;

struct RedactRule {
    name: &'static str,
    regex: LazyLock<Regex>,
    replacement: &'static str,
}
// Bearer/JWT Token → [TOKEN_REDACTED]
// 密钥/口令字段 → [SECRET_REDACTED]
// 身份证号 → [ID_CARD_REDACTED]
// 银行卡号 → [BANK_CARD_REDACTED]
// 手机号 → [PHONE_REDACTED]
// IP 地址 → [IP_REDACTED]
static RULES: [RedactRule; 6] = [
    RedactRule {
        name: "Bearer/JWT Token",
        regex: LazyLock::new(|| {
            Regex::new(r"(?i)(Bearer\s+[A-Za-z0-9\-._~+/]+=*|eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,})").unwrap()
        }),
        replacement: "[TOKEN_REDACTED]",
    },
    RedactRule {
        name: "密钥/口令字段",
        regex: LazyLock::new(|| {
            Regex::new(r#"(?i)((?:password|passwd|pwd|secret|api[_-]?key|access[_-]?token)\s*[:=]\s*["']?)([^\s,"'&;}\]]+)"#).unwrap()
        }),
        replacement: "${1}[SECRET_REDACTED]",
    },
    RedactRule {
        name: "身份证号",
        regex: LazyLock::new(|| {
            Regex::new(r"\b[1-9]\d{5}(?:19|20)\d{2}(?:0[1-9]|1[0-2])(?:0[1-9]|[12]\d|3[01])\d{3}[\dXx]\b").unwrap()
        }),
        replacement: "[ID_CARD_REDACTED]",
    },
    RedactRule {
        name: "银行卡号",
        regex: LazyLock::new(|| Regex::new(r"\b(?:62\d{14,17}|[3-6]\d{15,18})\b").unwrap()),
        replacement: "[BANK_CARD_REDACTED]",
    },
    RedactRule {
        name: "手机号",
        regex: LazyLock::new(|| Regex::new(r"\b1[3-9]\d{9}\b").unwrap()),
        replacement: "[PHONE_REDACTED]",
    },
    RedactRule {
        name: "IP 地址",
        regex: LazyLock::new(|| {
            Regex::new(r"\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b").unwrap()
        }),
        replacement: "[IP_REDACTED]",
    },
];

pub fn sanitize_text(input: &str) -> SanitizeResult {
    let mut current = input.to_string();
    let mut hits = Vec::new();
    let mut total_hits = 0usize;

    for rule in &RULES {
        let count = rule.regex.find_iter(&current).count();
        if count > 0 {
            current = rule.regex.replace_all(&current, rule.replacement).into_owned();
            total_hits += count;
            hits.push(SanitizeHit {
                rule_name: rule.name.to_string(),
                count,
            });
        }
    }

    SanitizeResult {
        sanitized_text: current,
        total_hits,
        hits,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_sensitive_fields_and_counts_hits() {
        let raw = "user phone=13812345678 id=35010219900101123X ip=10.20.30.40 Authorization: Bearer abc.def.ghi password=mySecret123";
        let result = sanitize_text(raw);
        //脱敏规则
        assert!(result.sanitized_text.contains("[PHONE_REDACTED]"));
        assert!(result.sanitized_text.contains("[ID_CARD_REDACTED]"));
        assert!(result.sanitized_text.contains("[IP_REDACTED]"));
        assert!(result.sanitized_text.contains("[TOKEN_REDACTED]"));
        assert!(result.sanitized_text.contains("password=[SECRET_REDACTED]"));
        assert!(!result.sanitized_text.contains("13812345678"));
        assert!(!result.sanitized_text.contains("mySecret123"));
        assert_eq!(result.total_hits, 5);
    }
}
