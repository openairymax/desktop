/* 工具/插件命令的 plugin_rpc 契约层：参数与返回结构以 tool_d 为准。
 * 对应 daemons/tool_d/src/plugin/plugin_rpc.c 的 plugin.list/plugin.execute。
 */
use serde_json::{json, Value};

pub fn execute_params(name: &str, input: &str) -> Value {
    json!({"name": name, "input": input})
}

pub fn execute_output(result: &Value) -> Result<Value, String> {
    result
        .get("output")
        .cloned()
        .ok_or_else(|| "plugin.execute 响应缺少 output".to_string())
}

pub fn parse_list(result: &Value) -> Result<Vec<Value>, String> {
    let plugins = result
        .get("plugins")
        .and_then(Value::as_array)
        .ok_or_else(|| "plugin.list 响应缺少 plugins 数组".to_string())?;
    let mut tools = Vec::with_capacity(plugins.len());
    for item in plugins {
        match item {
            Value::String(name) if !name.is_empty() => tools.push(json!({
                "name": name,
                "description": "",
                "category": "plugin",
                "status": "active"
            })),
            Value::Object(_) => tools.push(item.clone()),
            _ => return Err("plugin.list plugins 条目格式非法".to_string()),
        }
    }
    Ok(tools)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn execute_params_use_name_and_input() {
        let p = execute_params("file_read", "{\"path\":\"a.txt\"}");
        assert_eq!(p["name"], "file_read");
        assert_eq!(p["input"], "{\"path\":\"a.txt\"}");
        assert!(p.get("id").is_none());
        assert!(p.get("params").is_none());
    }

    #[test]
    fn execute_requires_output() {
        assert_eq!(execute_output(&json!({"output": "ok"})).unwrap(), "ok");
        assert!(execute_output(&json!({"result": "old"})).is_err());
    }

    #[test]
    fn list_parses_object_plugins() {
        let got = parse_list(&json!({"plugins": ["file_read", "shell_exec"], "total": 2})).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0]["name"], "file_read");
        let objs = parse_list(&json!({"plugins": [{"name": "x", "description": "d"}]})).unwrap();
        assert_eq!(objs[0]["description"], "d");
        assert!(parse_list(&json!([])).is_err());
        assert!(parse_list(&json!({"plugins": [1]})).is_err());
    }
}
