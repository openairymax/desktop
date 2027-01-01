// SPDX-FileCopyrightText: 2025-2026 SPHARX Ltd.
// SPDX-License-Identifier: AGPL-3.0-or-later OR Apache-2.0

// 桌面端凭据字段识别、脱敏与落盘剥离（0.1.21 B9-06/B9-13）。

use std::collections::HashMap;

pub fn is_secret_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.contains("apikey")
        || lower.contains("api_key")
        || lower.contains("api-key")
        || lower.contains("token")
        || lower.contains("secret")
        || lower.contains("password")
        || lower.contains("passwd")
        || lower.contains("credential")
        || lower.contains("authorization")
}

pub fn mask_secret(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 8 {
        return "***".to_string();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    if value.starts_with("sk-") {
        format!("sk-****{}", tail)
    } else {
        format!("****{}", tail)
    }
}

pub fn strip_secrets(settings: &mut HashMap<String, String>) {
    settings.retain(|key, _| !is_secret_key(key));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_and_strips_consistent_with_clients() {
        assert_eq!(mask_secret(""), "");
        assert_eq!(mask_secret("abcd1234"), "***");
        assert_eq!(mask_secret("sk-live-secret-token"), "sk-****oken");
        assert_eq!(mask_secret("plain-secret-value"), "****alue");
        let mut map = HashMap::new();
        map.insert("apiKey".to_string(), "sk-live".to_string());
        map.insert("gatewayUrl".to_string(), "http://127.0.0.1:2027".to_string());
        strip_secrets(&mut map);
        assert!(!map.contains_key("apiKey"));
        assert!(map.contains_key("gatewayUrl"));
    }
}
