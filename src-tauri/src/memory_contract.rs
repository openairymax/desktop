/* 记忆命令的 mem_d 契约层：请求字段与响应解析集中于此，
 * 前后端共享同一事实源（mem_d handlers/mem_handlers.c）。
 */
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MemoryEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub memory_type: String,
    pub content: String,
    pub source: Option<String>,
    pub metadata: Option<Value>,
    pub tokens: u32,
    pub created_at: String,
}

pub fn write_params(content: &str, metadata: &Value) -> Value {
    json!({"data": content, "metadata": metadata})
}

pub fn parse_write_id(result: &Value) -> Result<String, String> {
    result
        .get("record_id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "mem.write 响应缺少 record_id".to_string())
}

pub fn search_params(query: &str, limit: u32) -> Value {
    json!({"query": query, "limit": limit})
}

pub fn recent_params(limit: u32) -> Value {
    json!({"limit": limit})
}

pub fn get_params(record_id: &str) -> Value {
    json!({"record_id": record_id})
}

pub fn delete_params(record_id: &str) -> Value {
    json!({"record_id": record_id})
}

pub fn parse_search_hits(result: &Value) -> Result<Vec<String>, String> {
    let items = result
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| "mem.search 响应缺少 results 数组".to_string())?;
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let id = item
            .get("record_id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| "mem.search 结果缺少 record_id".to_string())?;
        ids.push(id.to_string());
    }
    Ok(ids)
}

fn metadata_value(raw: Option<&Value>) -> Option<Value> {
    match raw? {
        Value::String(text) => serde_json::from_str(text).ok(),
        other => Some(other.clone()),
    }
}

fn meta_str(meta: &Option<Value>, key: &str) -> Option<String> {
    meta.as_ref()?
        .get(key)?
        .as_str()
        .map(str::to_string)
}

fn build_entry(
    id: String,
    data: String,
    metadata: Option<Value>,
    created_at: String,
) -> MemoryEntry {
    let tokens = (data.chars().count() as f32 / 4.0).ceil() as u32;
    MemoryEntry {
        id,
        memory_type: meta_str(&metadata, "type").unwrap_or_else(|| "general".to_string()),
        content: data,
        source: meta_str(&metadata, "source"),
        metadata,
        tokens,
        created_at,
    }
}

pub fn parse_recent(result: &Value) -> Result<Vec<MemoryEntry>, String> {
    let items = result
        .get("records")
        .and_then(Value::as_array)
        .ok_or_else(|| "mem.recent 响应缺少 records 数组".to_string())?;
    let mut entries = Vec::with_capacity(items.len());
    for item in items {
        let id = item
            .get("record_id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| "mem.recent 记录缺少 record_id".to_string())?;
        let data = item
            .get("data")
            .and_then(Value::as_str)
            .ok_or_else(|| "mem.recent 记录缺少 data".to_string())?;
        let created = item
            .get("created_at")
            .and_then(Value::as_i64)
            .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
            .map(|dt| dt.to_rfc3339())
            .unwrap_or_default();
        let metadata = metadata_value(item.get("metadata"));
        entries.push(build_entry(id.to_string(), data.to_string(), metadata, created));
    }
    Ok(entries)
}

pub fn parse_get(record_id: &str, result: &Value) -> Result<MemoryEntry, String> {
    let data = result
        .get("data")
        .and_then(Value::as_str)
        .ok_or_else(|| "mem.get 响应缺少 data".to_string())?;
    let metadata = metadata_value(result.get("metadata"));
    Ok(build_entry(
        record_id.to_string(),
        data.to_string(),
        metadata,
        String::new(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_fields_match_mem_d() {
        let w = write_params("hello", &json!({"type": "fact"}));
        assert_eq!(w["data"], "hello");
        assert!(w.get("content").is_none());
        let s = search_params("hello", 10);
        assert_eq!(s["limit"], 10);
        assert!(s.get("top_k").is_none());
        assert_eq!(delete_params("r1")["record_id"], "r1");
        assert_eq!(get_params("r1")["record_id"], "r1");
    }

    #[test]
    fn write_requires_record_id() {
        assert!(parse_write_id(&json!({"record_id": "r1"})).is_ok());
        assert!(parse_write_id(&json!({"id": "r1"})).is_err());
        assert!(parse_write_id(&json!({})).is_err());
    }

    #[test]
    fn search_requires_results_and_record_id() {
        let ok = json!({"results": [{"record_id": "r1", "score": 0.5}]});
        assert_eq!(parse_search_hits(&ok).unwrap(), vec!["r1"]);
        assert!(parse_search_hits(&json!({"hits": []})).is_err());
        assert!(parse_search_hits(&json!({"results": [{"id": "r1"}]})).is_err());
    }

    #[test]
    fn recent_parses_mem_d_records() {
        let raw = json!({"records": [{"record_id": "r1", "created_at": 1700000000i64,
            "data": "abc", "metadata": "{\"type\":\"fact\",\"source\":\"ui\"}"}]});
        let got = parse_recent(&raw).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].id, "r1");
        assert_eq!(got[0].memory_type, "fact");
        assert_eq!(got[0].source.as_deref(), Some("ui"));
        assert_eq!(got[0].content, "abc");
        assert!(parse_recent(&json!({"items": []})).is_err());
    }

    #[test]
    fn get_hydrates_content_and_metadata() {
        let raw = json!({"data": "remembered", "length": 10,
            "metadata": "{\"type\":\"note\"}"});
        let got = parse_get("r9", &raw).unwrap();
        assert_eq!(got.id, "r9");
        assert_eq!(got.content, "remembered");
        assert_eq!(got.memory_type, "note");
        assert!(parse_get("r9", &json!({"content": "old"})).is_err());
    }
}
