use crate::backend_client::{BackendClient, BackendConfig};
use crate::cli::{self, CliCommandResult, CliConfig};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::State;

const ALLOWED_CLI_COMMANDS: &[&str] = &[
    "docker", "git", "cargo", "npm", "node", "python3", "python", "pip", "make", "cmake",
    "agentrt", "airymax",
];

fn validate_path(path: &str) -> Result<std::path::PathBuf, String> {
    let p = std::path::Path::new(path);
    // If path exists, canonicalize directly; otherwise canonicalize parent + join filename
    let canonical = if p.exists() {
        p.canonicalize().map_err(|e| format!("Invalid path {}: {}", path, e))?
    } else {
        let parent = match p.parent() {
            Some(parent) => parent.to_path_buf(),
            None => std::env::current_dir().map_err(|e| format!("Invalid path {}: {}", path, e))?,
        };
        let parent_canonical = parent
            .canonicalize()
            .map_err(|e| format!("Invalid parent path for {}: {}", path, e))?;
        parent_canonical.join(
            p.file_name()
                .ok_or_else(|| format!("Invalid path (no filename): {}", path))?,
        )
    };

    let home = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("/"));
    let config_dir = dirs::config_dir().unwrap_or_else(|| home.clone());
    let data_dir = dirs::data_dir().unwrap_or_else(|| home.clone());
    let mut project_dirs: Vec<std::path::PathBuf> = vec![
        home,
        config_dir,
        data_dir,
        std::env::temp_dir(),
    ];
    // 系统日志目录仅在 POSIX 存在；Windows 无 /var/log。
    #[cfg(unix)]
    project_dirs.push(std::path::PathBuf::from("/var/log"));

    // 允许目录按真实路径比较：macOS 的 /tmp、/var 均为符号链接，未规范化
    // 会让合法路径被判为越界。
    let project_dirs: Vec<std::path::PathBuf> =
        project_dirs.into_iter().filter_map(|d| d.canonicalize().ok()).collect();

    let allowed = project_dirs.iter().any(|dir| canonical.starts_with(dir));
    if !allowed {
        return Err(format!(
            "Access denied: path {} is outside allowed directories",
            path
        ));
    }

    Ok(canonical)
}

fn validate_cli_command(command: &str) -> Result<(), String> {
    let base = std::path::Path::new(command)
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or(command);

    if !ALLOWED_CLI_COMMANDS.contains(&base) {
        return Err(format!(
            "Command '{}' is not allowed. Allowed commands: {}",
            base,
            ALLOWED_CLI_COMMANDS.join(", ")
        ));
    }
    Ok(())
}

fn validate_url(url: &str) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url)
        .map_err(|e| format!("Invalid URL '{}': {}", url, e))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!(
            "Only http:// and https:// URLs are allowed, got: {}",
            url
        ));
    }
    if parsed.host_str().is_none() {
        return Err(format!("URL has no host: {}", url));
    }
    Ok(())
}

pub struct AppState {
    pub config: Mutex<CliConfig>,
    pub backend: BackendClient,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            config: Mutex::new(CliConfig::default()),
            backend: BackendClient::new(BackendConfig::default()),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub os: String,
    pub os_version: String,
    pub architecture: String,
    pub cpu_cores: usize,
    pub total_memory_gb: f64,
    pub free_memory_gb: f64,
    pub hostname: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceStatus {
    pub name: String,
    pub status: String,
    pub healthy: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uptime_seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_active: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TaskInfo {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
    pub status: String,
    pub progress: f32,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[tauri::command]
pub async fn get_system_info(state: State<'_, AppState>) -> Result<SystemInfo, String> {
    let _ = state;
    let mut sys = sysinfo::System::new_all();
    sys.refresh_cpu_usage();

    let os = sysinfo::System::name().unwrap_or_else(|| "Unknown".to_string());
    let os_version = sysinfo::System::os_version().unwrap_or_else(|| "Unknown".to_string());
    let architecture = std::env::consts::ARCH.to_string();
    let cpu_cores = sys.cpus().len();
    let total_memory_gb = sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    let free_memory_gb = sys.available_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    let hostname = sysinfo::System::host_name().unwrap_or_else(|| "Unknown".to_string());

    Ok(SystemInfo {
        os,
        os_version,
        architecture,
        cpu_cores,
        total_memory_gb,
        free_memory_gb,
        hostname,
    })
}

#[tauri::command]
pub async fn execute_cli_command(
    command: String,
    args: Vec<String>,
    state: State<'_, AppState>,
) -> Result<CliCommandResult, String> {
    validate_cli_command(&command)?;

    let config = state.config.lock().map_err(|e| e.to_string())?;

    let working_dir = config.detect_project_root().ok();

    let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();

    cli::execute_command(
        &command,
        &args_refs,
        working_dir.as_deref(),
        config.timeout_seconds,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_service_status(state: State<'_, AppState>) -> Result<Vec<ServiceStatus>, String> {
    let config = state.config.lock().map_err(|e| e.to_string())?;
    let docker_dir = config.get_docker_dir().map_err(|e| e.to_string())?;

    let result = cli::execute_command(
        "docker",
        &["compose", "ps", "--format", "json"],
        Some(&docker_dir),
        30,
    )
    .map_err(|e| e.to_string())?;

    if !result.success {
        return Err(format!("Failed to get service status: {}", result.stderr));
    }

    let mut services = Vec::new();

    for line in result.stdout.lines() {
        if line.trim().is_empty() {
            continue;
        }

        let parsed: serde_json::Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let name = parsed["Name"].as_str().unwrap_or("unknown").to_string();
        let status = parsed["Status"].as_str().unwrap_or("unknown").to_string();

        let healthy = status.contains("running") || status.contains("healthy");
        let port = parsed["Publishers"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|p| p["PublishedPort"].as_u64())
            .map(|p| p as u16);

        services.push(ServiceStatus {
            name,
            status,
            healthy,
            uptime_seconds: None,
            port,
        });
    }

    Ok(services)
}

#[tauri::command]
pub async fn start_services(
    mode: String,
    state: State<'_, AppState>,
) -> Result<CliCommandResult, String> {
    let config = state.config.lock().map_err(|e| e.to_string())?;
    let docker_dir = config.get_docker_dir().map_err(|e| e.to_string())?;

    let args = match mode.as_str() {
        "prod" => vec![
            "compose".to_string(),
            "--env-file".to_string(),
            "../.env.production".to_string(),
            "-f".to_string(),
            "docker-compose.prod.yml".to_string(),
            "up".to_string(),
            "-d".to_string(),
        ],
        _ => vec![
            "compose".to_string(),
            "up".to_string(),
            "-d".to_string(),
        ],
    };

    let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    cli::execute_command("docker", &args_refs, Some(&docker_dir), 300).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_services(state: State<'_, AppState>) -> Result<CliCommandResult, String> {
    let config = state.config.lock().map_err(|e| e.to_string())?;
    let docker_dir = config.get_docker_dir().map_err(|e| e.to_string())?;

    cli::execute_command("docker", &["compose", "down"], Some(&docker_dir), 120)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn restart_services(
    mode: String,
    state: State<'_, AppState>,
) -> Result<CliCommandResult, String> {
    stop_services(state.clone()).await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    start_services(mode, state).await
}

#[tauri::command]
pub async fn get_logs(
    service: Option<String>,
    tail: Option<u32>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let config = state.config.lock().map_err(|e| e.to_string())?;
    let docker_dir = config.get_docker_dir().map_err(|e| e.to_string())?;

    let tail_count = tail.unwrap_or(100).to_string();

    let mut args: Vec<String> = vec![
        "compose".to_string(),
        "logs".to_string(),
        "--tail".to_string(),
        tail_count,
    ];

    if let Some(svc) = service {
        args.push(svc);
    }

    let args_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();

    let result = cli::execute_command("docker", &args_refs, Some(&docker_dir), 30)
        .map_err(|e| e.to_string())?;

    if result.success {
        Ok(result.stdout)
    } else {
        Err(format!("Failed to get logs: {}", result.stderr))
    }
}

#[tauri::command]
pub async fn get_health_status(state: State<'_, AppState>) -> Result<Vec<ServiceStatus>, String> {
    let services = get_service_status(state).await?;

    let health_results: Vec<ServiceStatus> = services
        .into_iter()
        .map(|mut svc| {
            svc.healthy = svc.status.contains("running") || svc.status.contains("healthy");
            svc
        })
        .collect();

    Ok(health_results)
}

#[tauri::command]
pub async fn read_config_file(path: String, _state: State<'_, AppState>) -> Result<String, String> {
    use std::fs;

    let validated = validate_path(&path)?;
    fs::read_to_string(&validated).map_err(|e| format!("Failed to read {}: {}", path, e))
}

#[tauri::command]
pub async fn write_config_file(
    path: String,
    content: String,
    _state: State<'_, AppState>,
) -> Result<(), String> {
    use std::fs;

    let validated = validate_path(&path)?;
    fs::write(&validated, &content).map_err(|e| format!("Failed to write {}: {}", path, e))
}

#[tauri::command]
pub async fn list_agents(state: State<'_, AppState>) -> Result<Vec<AgentInfo>, String> {
    match state.backend.list_agents().await {
        Ok(agents) => {
            let result: Vec<AgentInfo> = agents
                .into_iter()
                .map(|a| AgentInfo {
                    id: a.id,
                    name: a.name,
                    r#type: a.agent_type,
                    status: a.status,
                    task_count: a.task_count,
                    last_active: a.last_active,
                    description: a.description,
                    capabilities: a.capabilities,
                    config: a.config,
                    created_at: a.created_at,
                })
                .collect();
            Ok(result)
        }
        Err(e) => {
            log::warn!("Gateway unavailable for list_agents: {}", e);
            Err(format!(
                "Failed to list agents: {}. Please ensure AgentRT Gateway is running.",
                e
            ))
        }
    }
}

#[tauri::command]
pub async fn get_agent_details(
    agent_id: String,
    state: State<'_, AppState>,
) -> Result<AgentInfo, String> {
    let agents = list_agents(state).await?;
    agents
        .into_iter()
        .find(|a| a.id == agent_id)
        .ok_or_else(|| format!("Agent not found: {}", agent_id))
}

#[tauri::command]
pub async fn submit_task(
    agent_id: String,
    task_description: String,
    priority: Option<String>,
    state: State<'_, AppState>,
) -> Result<TaskInfo, String> {
    use crate::backend_client::TaskSubmission;

    let submission = TaskSubmission {
        agent_id: agent_id.clone(),
        description: task_description.clone(),
        priority: priority.clone(),
        parameters: None,
    };

    match state.backend.submit_task(&submission).await {
        Ok(task) => Ok(TaskInfo {
            id: task.id,
            agent_id: task.agent_id,
            name: task.name,
            type_: task.type_,
            status: task.status,
            progress: task.progress,
            created_at: task.created_at,
            updated_at: task.updated_at,
            result: task.result,
            error: task.error,
        }),
        Err(e) => {
            log::warn!("Backend unavailable for submit_task: {}", e);
            Err(format!("Failed to submit task: {}", e))
        }
    }
}

#[tauri::command]
pub async fn get_task_status(
    task_id: String,
    state: State<'_, AppState>,
) -> Result<TaskInfo, String> {
    match state.backend.get_task(&task_id).await {
        Ok(task) => Ok(TaskInfo {
            id: task.id,
            agent_id: task.agent_id,
            name: task.name,
            type_: task.type_,
            status: task.status,
            progress: task.progress,
            created_at: task.created_at,
            updated_at: task.updated_at,
            result: task.result,
            error: task.error,
        }),
        Err(e) => {
            log::warn!("Backend unavailable for get_task_status: {}", e);
            Err(format!("Failed to get task status: {}", e))
        }
    }
}

#[tauri::command]
pub async fn cancel_task(task_id: String, state: State<'_, AppState>) -> Result<(), String> {
    match state.backend.cancel_task(&task_id).await {
        Ok(()) => {
            log::info!("Task cancelled: {}", task_id);
            Ok(())
        }
        Err(e) => {
            log::warn!("Backend unavailable for cancel_task: {}", e);
            Err(format!("Failed to cancel task: {}", e))
        }
    }
}

#[tauri::command]
pub async fn open_terminal(
    working_dir: Option<String>,
    _state: State<'_, AppState>,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let dir = working_dir.unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        });

        let path = std::path::Path::new(&dir);
        if !path.is_dir() {
            return Err(format!("Working directory does not exist: {}", dir));
        }

        std::process::Command::new("open")
            .args(["-a", "Terminal", &dir])
            .spawn()
            .map_err(|e| format!("Failed to open terminal: {}", e))?;
    }

    #[cfg(target_os = "windows")]
    {
        let dir = working_dir
            .unwrap_or_else(|| std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".to_string()));
        let path = std::path::Path::new(&dir);
        if !path.is_dir() {
            return Err(format!("Working directory does not exist: {}", dir));
        }

        std::process::Command::new("cmd")
            .arg("/K")
            .current_dir(path)
            .spawn()
            .map_err(|e| format!("Failed to open terminal: {}", e))?;
    }

    #[cfg(target_os = "linux")]
    {
        let dir = working_dir.unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        });
        let path = std::path::Path::new(&dir);
        if !path.is_dir() {
            return Err(format!("Working directory does not exist: {}", dir));
        }

        let terminals = ["gnome-terminal", "konsole", "xfce4-terminal", "xterm"];
        for terminal in &terminals {
            if which::which(terminal).is_ok() {
                let mut cmd = std::process::Command::new(terminal);
                cmd.current_dir(path);
                match *terminal {
                    "gnome-terminal" | "xfce4-terminal" => {
                        cmd.arg(format!("--working-directory={}", dir));
                    }
                    "konsole" => {
                        cmd.args(["--workdir", &dir]);
                    }
                    _ => {}
                }
                cmd.spawn()
                    .map_err(|e| format!("Failed to open terminal: {}", e))?;
                return Ok(());
            }
        }

        return Err("No compatible terminal found".to_string());
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        return Err("Unsupported operating system".to_string());
    }

    #[allow(unreachable_code)]
    Ok(())
}

#[tauri::command]
pub async fn open_browser(url: String, _state: State<'_, AppState>) -> Result<(), String> {
    validate_url(&url)?;
    webbrowser::open(&url).map_err(|e| format!("Failed to open browser: {}", e))
}

#[tauri::command]
pub async fn check_for_updates(_state: State<'_, AppState>) -> Result<UpdateInfo, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    log::info!("Checking for updates. Current version: {}", current_version);

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {}", e))?;

    let release_url = "https://api.github.com/repos/openairymax/agentrt/releases/latest";

    match client.get(release_url).send().await {
        Ok(resp) => {
            if resp.status().is_success() {
                let json: serde_json::Value = resp
                    .json()
                    .await
                    .map_err(|e| format!("Failed to parse release response: {}", e))?;

                let latest_version = json
                    .get("tag_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .trim_start_matches('v')
                    .to_string();

                let release_notes = json
                    .get("body")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();

                let html_url = json
                    .get("html_url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("https://github.com/openairymax/agentrt/releases")
                    .to_string();

                let update_available = current_version != latest_version;

                log::info!(
                    "Update check complete: current={}, latest={}, update={}",
                    current_version,
                    latest_version,
                    update_available
                );

                Ok(UpdateInfo {
                    current_version,
                    latest_version,
                    update_available,
                    release_url: html_url,
                    release_notes,
                })
            } else {
                log::warn!("GitHub API returned status {}", resp.status());
                Ok(UpdateInfo {
                    current_version,
                    latest_version: "unknown".to_string(),
                    update_available: false,
                    release_url: "https://github.com/openairymax/agentrt/releases".to_string(),
                    release_notes: format!("Unable to check for updates (HTTP {})", resp.status()),
                })
            }
        }
        Err(e) => {
            log::warn!("Network error checking for updates: {}", e);
            Ok(UpdateInfo {
                current_version,
                latest_version: "unknown".to_string(),
                update_available: false,
                release_url: "https://github.com/openairymax/agentrt/releases".to_string(),
                release_notes: format!("Unable to check for updates: {}", e),
            })
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
}

#[tauri::command]
pub async fn get_version_info(_state: State<'_, AppState>) -> Result<VersionInfo, String> {
    Ok(VersionInfo {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        build_time: option_env!("VERGEN_BUILD_TIMESTAMP")
            .unwrap_or("unknown")
            .to_string(),
        git_commit: option_env!("VERGEN_GIT_SHA")
            .unwrap_or("unknown")
            .to_string(),
        rust_version: option_env!("RUSTC_VERSION")
            .unwrap_or("unknown")
            .to_string(),
        tauri_version: option_env!("TAURI_VERSION")
            .unwrap_or("unknown")
            .to_string(),
    })
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub app_version: String,
    pub build_time: String,
    pub git_commit: String,
    pub rust_version: String,
    pub tauri_version: String,
}

// ==================== LLM / AI Chat Commands ====================

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LLMChatMessage {
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LLMChatRequest {
    pub provider_id: String,
    pub messages: Vec<LLMChatMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<serde_json::Value>,
    /// agent.run 会话 ID（可选，多轮对话上下文延续）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// 目标 Agent ID（兼容旧前端调用；gateway 契约 agent.run 仅接受
    /// {prompt, session_id?}，该字段已忽略）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LLMChatResponse {
    pub id: String,
    pub content: String,
    pub role: String,
    pub model: String,
    pub finish_reason: String,
    pub usage: UsageInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UsageInfo {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

#[tauri::command]
pub async fn llm_chat(
    request: LLMChatRequest,
    state: State<'_, AppState>,
) -> Result<LLMChatResponse, String> {
    use crate::llm_client::{ChatMessage, ChatRequest, LLMClient};

    let model = request.model.as_deref().unwrap_or("default").to_string();

    log::info!(
        "LLM chat request via gateway agent.run: provider={}, model={}, messages={}",
        request.provider_id,
        model,
        request.messages.len()
    );

    // gateway 侧管理 secrets / API key，桌面端不再读取任何厂商密钥环境变量
    let messages: Vec<ChatMessage> = request
        .messages
        .iter()
        .map(|m| ChatMessage {
            role: m.role.clone(),
            content: m.content.clone(),
            name: None,
            tool_calls: m.tool_calls.clone(),
            tool_call_id: m.tool_call_id.clone(),
        })
        .collect();

    // gateway 契约 agent.run {prompt, session_id?}：忽略 agent_id（不向 gateway 下发）
    if request.agent_id.is_some() {
        log::warn!("llm_chat: agent_id 已忽略（agent.run 契约仅支持 prompt/session_id）");
    }
    let chat_request = ChatRequest {
        model,
        messages,
        temperature: request.temperature,
        max_tokens: request.max_tokens,
        stream: request.stream,
        tools: request.tools,
        top_p: None,
        session_id: request.session_id,
    };

    let client = LLMClient::new(state.backend.get_gateway_url().await);
    match client.chat(&chat_request).await {
        Ok(response) => {
            log::info!(
                "LLM response received: tokens={}, finish_reason={}",
                response.usage.total_tokens,
                response.finish_reason
            );
            Ok(LLMChatResponse {
                id: response.id,
                content: response.content,
                role: response.role,
                model: response.model,
                finish_reason: response.finish_reason,
                usage: UsageInfo {
                    prompt_tokens: response.usage.prompt_tokens,
                    completion_tokens: response.usage.completion_tokens,
                    total_tokens: response.usage.total_tokens,
                },
                tool_calls: response.tool_calls,
            })
        }
        Err(e) => {
            log::error!("LLM API call via gateway failed: {}", e);
            Err(format!(
                "LLM API call failed: {}. Please ensure AgentRT Gateway is running at the configured endpoint.",
                e
            ))
        }
    }
}

#[tauri::command]
pub async fn test_llm_connection(
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    use crate::llm_client::LLMClient;

    log::info!(
        "Testing gateway LLM connectivity (provider hint: {})",
        provider_id
    );

    // 通过 gateway llm.list_models / info.health 验证连通，不再直连厂商
    let client = LLMClient::new(state.backend.get_gateway_url().await);
    match client.test_connection().await {
        Ok(result) => Ok(serde_json::json!({
            "success": result.success,
            "message": result.message,
            "latency_ms": result.latency_ms,
            "models": result.models
        })),
        Err(e) => Err(format!("Connection test failed: {}", e)),
    }
}

#[tauri::command]
pub async fn list_llm_providers(
    state: State<'_, AppState>,
) -> Result<Vec<serde_json::Value>, String> {
    // 基于 gateway llm.list_models 的真实返回，不再硬编码 provider 列表
    let result = state
        .backend
        .send_jsonrpc("llm.list_models", serde_json::json!({}))
        .await
        .map_err(|e| format!("Failed to list models from gateway: {}", e))?;

    let gateway_url = state.backend.get_gateway_url().await;
    let models = result
        .as_array()
        .or_else(|| result.get("models").and_then(|v| v.as_array()))
        .cloned()
        .unwrap_or_default();

    let providers: Vec<serde_json::Value> = models
        .iter()
        .filter_map(|m| {
            let model = m
                .get("id")
                .or_else(|| m.get("name"))
                .or_else(|| m.get("model"))
                .and_then(|v| v.as_str())?
                .to_string();
            Some(serde_json::json!({
                "id": format!("model-{}", model),
                "name": model,
                "type": "gateway",
                "base_url": gateway_url,
                "model": model,
                "configured": true
            }))
        })
        .collect();

    if providers.is_empty() {
        return Err("Gateway returned no models (llm.list_models empty)".to_string());
    }
    Ok(providers)
}

#[tauri::command]
pub async fn save_llm_provider(
    config: serde_json::Value,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    log::info!("Saving LLM provider via gateway llm.save_provider");

    // g7：真实落盘与热重载都在 llm_d 服务域完成，桌面端只做透传；
    // 校验/重载失败由网关错误码原样回给前端，不再本地伪造成功。
    state
        .backend
        .send_jsonrpc("llm.save_provider", serde_json::json!({ "config": config }))
        .await
        .map_err(|e| format!("Failed to save LLM provider: {}", e))
}

#[tauri::command]
pub async fn delete_llm_provider(
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    log::info!("Deleting LLM provider {} via gateway llm.delete_provider", provider_id);

    let result = state
        .backend
        .send_jsonrpc(
            "llm.delete_provider",
            serde_json::json!({ "provider_id": provider_id }),
        )
        .await
        .map_err(|e| format!("Failed to delete LLM provider: {}", e))?;

    if result
        .get("deleted")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        Ok(())
    } else {
        Err(format!(
            "Gateway did not confirm provider deletion: {}",
            result
        ))
    }
}

// ==================== Memory System Commands ====================

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MemoryEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub memory_type: String,
    pub content: String,
    pub source: Option<String>,
    pub metadata: Option<serde_json::Value>,
    pub tokens: u32,
    pub created_at: String,
}

/// 解析 gateway mem.* 返回的记忆条目列表（容错：兼容 entries/memories/results 等字段）
fn parse_memory_entries(result: &serde_json::Value) -> Vec<MemoryEntry> {
    let items = result
        .as_array()
        .or_else(|| result.get("entries").and_then(|v| v.as_array()))
        .or_else(|| result.get("memories").and_then(|v| v.as_array()))
        .or_else(|| result.get("results").and_then(|v| v.as_array()))
        .cloned()
        .unwrap_or_default();
    items
        .iter()
        .filter_map(|item| {
            let id = item
                .get("id")
                .and_then(|v| v.as_str())
                .or_else(|| item.get("memory_id").and_then(|v| v.as_str()))?
                .to_string();
            let content = item
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let memory_type = item
                .get("type")
                .and_then(|v| v.as_str())
                .or_else(|| {
                    item.get("metadata")
                        .and_then(|m| m.get("type"))
                        .and_then(|v| v.as_str())
                })
                .unwrap_or("general")
                .to_string();
            Some(MemoryEntry {
                id,
                memory_type,
                content,
                source: item
                    .get("source")
                    .and_then(|v| v.as_str())
                    .or_else(|| {
                        item.get("metadata")
                            .and_then(|m| m.get("source"))
                            .and_then(|v| v.as_str())
                    })
                    .map(|s| s.to_string()),
                metadata: item.get("metadata").cloned(),
                tokens: item.get("tokens").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                created_at: item
                    .get("created_at")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect()
}

#[tauri::command]
pub async fn memory_store(
    memory_type: String,
    content: String,
    source: Option<String>,
    metadata: Option<serde_json::Value>,
    state: State<'_, AppState>,
) -> Result<MemoryEntry, String> {
    // gateway 契约：mem.write {content, metadata?}，type/source 并入 metadata
    let mut meta = metadata.clone().unwrap_or_else(|| serde_json::json!({}));
    if let Some(obj) = meta.as_object_mut() {
        obj.insert("type".to_string(), serde_json::Value::String(memory_type.clone()));
        if let Some(src) = &source {
            obj.insert("source".to_string(), serde_json::Value::String(src.clone()));
        }
    }

    let body = serde_json::json!({
        "content": content,
        "metadata": meta
    });

    match state.backend.send_jsonrpc("mem.write", body).await {
        Ok(result) => {
            let id = result
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("mem-unknown")
                .to_string();
            log::info!("Memory stored via gateway: type={}, id={}", memory_type, id);
            Ok(MemoryEntry {
                id,
                memory_type,
                content,
                source,
                metadata,
                tokens: ((content.len() as f32) / 4.0).ceil() as u32,
                created_at: result
                    .get("created_at")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| chrono::Utc::now().to_rfc3339()),
            })
        }
        Err(e) => {
            log::error!("Gateway unavailable for memory_store: {}", e);
            Err(format!(
                "Gateway unavailable: {}. Please ensure AgentRT Gateway is running.",
                e
            ))
        }
    }
}

#[tauri::command]
pub async fn memory_search(
    query: String,
    limit: Option<u32>,
    type_filter: Option<String>,
    _min_relevance: Option<f64>,
    state: State<'_, AppState>,
) -> Result<Vec<MemoryEntry>, String> {
    // gateway 契约：mem.search {query, top_k?}；type_filter 无对应参数，仅记日志
    if let Some(tf) = &type_filter {
        log::warn!("memory_search: type_filter '{}' ignored (mem.search 契约不支持)", tf);
    }

    let body = serde_json::json!({
        "query": query,
        "top_k": limit.unwrap_or(10)
    });

    match state.backend.send_jsonrpc("mem.search", body).await {
        Ok(result) => Ok(parse_memory_entries(&result)),
        Err(e) => {
            log::error!("Gateway unavailable for memory_search: {}", e);
            Err(format!(
                "Gateway unavailable: {}. Please ensure AgentRT Gateway is running.",
                e
            ))
        }
    }
}

#[tauri::command]
pub async fn memory_list(
    type_filter: Option<String>,
    limit: Option<u32>,
    state: State<'_, AppState>,
) -> Result<Vec<MemoryEntry>, String> {
    // gateway 白名单无 mem.list，使用 mem.search 空查询近似“列出全部”
    if let Some(tf) = &type_filter {
        log::warn!("memory_list: type_filter '{}' ignored (mem.search 契约不支持)", tf);
    }

    let body = serde_json::json!({
        "query": "",
        "top_k": limit.unwrap_or(50)
    });

    match state.backend.send_jsonrpc("mem.search", body).await {
        Ok(result) => Ok(parse_memory_entries(&result)),
        Err(e) => {
            log::error!("Gateway unavailable for memory_list: {}", e);
            Err(format!(
                "Gateway unavailable: {}. Please ensure AgentRT Gateway is running.",
                e
            ))
        }
    }
}

#[tauri::command]
pub async fn memory_delete(memory_id: String, state: State<'_, AppState>) -> Result<(), String> {
    // gateway 契约：mem.delete {id}
    let body = serde_json::json!({"id": memory_id});

    match state.backend.send_jsonrpc("mem.delete", body).await {
        Ok(_) => {
            log::info!("Memory deleted via gateway: {}", memory_id);
            Ok(())
        }
        Err(e) => {
            log::error!("Gateway unavailable for memory_delete: {}", e);
            Err(format!(
                "Gateway unavailable: {}. Please ensure AgentRT Gateway is running.",
                e
            ))
        }
    }
}

#[tauri::command]
pub async fn memory_clear(
    type_filter: Option<String>,
    _state: State<'_, AppState>,
) -> Result<u64, String> {
    log::warn!("memory_clear requested (type_filter={:?})", type_filter);
    // gateway 白名单无 mem.clear / mem.delete_all，无法批量清空
    Err("Gateway 白名单无 mem.clear 方法，不支持批量清空记忆。请使用 mem.delete 逐条删除。".to_string())
}

#[tauri::command]
pub async fn context_window_stats(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    // gateway 契约：mem.count {}
    match state
        .backend
        .send_jsonrpc("mem.count", serde_json::json!({}))
        .await
    {
        Ok(result) => Ok(result),
        Err(e) => {
            log::error!("Gateway unavailable for context_window_stats: {}", e);
            Err(format!(
                "Gateway unavailable: {}. Please ensure AgentRT Gateway is running.",
                e
            ))
        }
    }
}

// ==================== Cognitive Loop / Tool Commands ====================

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CognitiveStep {
    phase: String,
    thought: String,
    detail: Option<String>,
    timestamp: String,
    tool_call: Option<serde_json::Value>,
}

#[tauri::command]
pub async fn run_cognitive_loop(
    input: String,
    tools: Option<serde_json::Value>,
    state: State<'_, AppState>,
) -> Result<Vec<CognitiveStep>, String> {
    log::info!(
        "Starting cognitive loop for input: {} ({} chars)",
        &input[..input.len().min(50)],
        input.len()
    );

    // gateway 契约：think.process {prompt}（白名单无 cognitive_loop.start，语义近似）
    if let Some(t) = &tools {
        log::warn!("run_cognitive_loop: tools 参数已忽略（think.process 契约仅接受 prompt）: {}", t);
    }
    let params = serde_json::json!({
        "prompt": input
    });

    match state.backend.send_jsonrpc("think.process", params).await {
        Ok(result) => {
            let steps_json = result
                .get("steps")
                .or_else(|| result.get("result")?.get("steps"))
                .cloned()
                .unwrap_or(result.clone());

            if let Some(steps_arr) = steps_json.as_array() {
                let steps: Vec<CognitiveStep> = steps_arr
                    .iter()
                    .filter_map(|s| {
                        Some(CognitiveStep {
                            phase: s.get("phase")?.as_str()?.to_string(),
                            thought: s
                                .get("thought")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_string(),
                            detail: s
                                .get("detail")
                                .and_then(|d| d.as_str())
                                .map(|s| s.to_string()),
                            timestamp: s
                                .get("timestamp")
                                .and_then(|t| t.as_str())
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| chrono::Utc::now().to_rfc3339()),
                            tool_call: s.get("tool_call").cloned(),
                        })
                    })
                    .collect();

                if !steps.is_empty() {
                    log::info!("Cognitive loop completed with {} real steps", steps.len());
                    return Ok(steps);
                }
            }

            log::warn!("Cognitive loop returned empty steps from backend");
            Ok(vec![])
        }
        Err(e) => {
            log::warn!(
                "Backend cognitive loop unavailable, returning structured error: {}",
                e
            );
            Err(format!("Cognitive loop failed: {}. Ensure AgentRT Gateway is running at the configured endpoint.", e))
        }
    }
}

#[tauri::command]
pub async fn call_tool(
    name: String,
    arguments: String,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    log::info!(
        "Tool called: {}({})",
        name,
        &arguments[..arguments.len().min(100)]
    );

    let parsed_args = serde_json::from_str::<serde_json::Value>(&arguments)
        .unwrap_or_else(|_| serde_json::json!({"raw": arguments}));

    // gateway 契约：plugin.execute {id, params}
    let params = serde_json::json!({
        "id": name,
        "params": parsed_args
    });

    match state.backend.send_jsonrpc("plugin.execute", params).await {
        Ok(result) => {
            let tool_call_id = format!("tc_{}", uuid::Uuid::new_v4());
            let output = result
                .get("output")
                .or_else(|| result.get("result")?.get("output"))
                .or_else(|| result.get("data"))
                .cloned()
                .unwrap_or_else(|| {
                    serde_json::Value::String(format!(
                        "Tool '{}' executed successfully via AgentRT Gateway",
                        name
                    ))
                });

            log::info!("Tool {} executed successfully", name);
            Ok(serde_json::json!({
                "tool_call_id": tool_call_id,
                "output": output,
                "status": "success"
            }))
        }
        Err(e) => {
            // 移除本地兜底执行：工具一律由 gateway 执行，失败直接返回错误
            log::warn!("Tool {} execution failed via gateway: {}", name, e);
            Err(format!(
                "Tool '{}' execution failed: {}. Please ensure AgentRT Gateway is running.",
                name, e
            ))
        }
    }
}

#[tauri::command]
pub async fn list_tools(state: State<'_, AppState>) -> Result<Vec<serde_json::Value>, String> {
    // gateway 契约：plugin.list {}
    match state
        .backend
        .send_jsonrpc("plugin.list", serde_json::json!({}))
        .await
    {
        Ok(result) => {
            if let Some(tools) = result.as_array() {
                Ok(tools.clone())
            } else {
                Ok(vec![])
            }
        }
        Err(e) => {
            log::warn!("Gateway unavailable for list_tools: {}", e);
            Err(format!(
                "Gateway unavailable for list_tools: {}. Please ensure AgentRT Gateway is running.",
                e
            ))
        }
    }
}

#[tauri::command]
pub async fn runtime_metrics(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    match state.backend.get_metrics().await {
        Ok(metrics) => Ok(metrics),
        Err(e) => {
            log::error!("Backend unavailable for runtime_metrics: {}", e);
            Err(format!(
                "Backend unavailable: {}. Please ensure AgentRT Gateway is running.",
                e
            ))
        }
    }
}

// ==================== Extended Task Commands ====================

#[tauri::command]
pub async fn list_tasks(state: State<'_, AppState>) -> Result<Vec<TaskInfo>, String> {
    match state.backend.list_tasks().await {
        Ok(tasks) => {
            let result: Vec<TaskInfo> = tasks
                .into_iter()
                .map(|t| TaskInfo {
                    id: t.id,
                    agent_id: t.agent_id,
                    name: t.name,
                    type_: t.type_,
                    status: t.status,
                    progress: t.progress,
                    created_at: t.created_at,
                    updated_at: t.updated_at,
                    result: t.result,
                    error: t.error,
                })
                .collect();
            Ok(result)
        }
        Err(e) => {
            log::warn!("Gateway unavailable for list_tasks: {}", e);
            Err(format!(
                "Failed to list tasks: {}. Please ensure AgentRT Gateway is running.",
                e
            ))
        }
    }
}

#[tauri::command]
pub async fn delete_task(task_id: String, state: State<'_, AppState>) -> Result<(), String> {
    match state.backend.cancel_task(&task_id).await {
        Ok(()) => {
            log::info!("Task deleted: {}", task_id);
            Ok(())
        }
        Err(e) => {
            log::warn!("Gateway unavailable for delete_task: {}", e);
            Err(format!("Failed to delete task: {}", e))
        }
    }
}

#[tauri::command]
pub async fn restart_task(task_id: String, state: State<'_, AppState>) -> Result<TaskInfo, String> {
    // gateway 契约：sched.dag_submit {dag:{nodes:[{id,goal,role,depends}]}}
    // 说明：重启任务以单节点 DAG 重新提交（gateway 白名单无 task.restart）
    let body = serde_json::json!({
        "dag": {
            "nodes": [
                {
                    "id": uuid::Uuid::new_v4().to_string(),
                    "goal": format!("Restart task {}", task_id),
                    "role": "agent",
                    "depends": []
                }
            ]
        }
    });

    match state.backend.send_jsonrpc("sched.dag_submit", body).await {
        Ok(result) => Ok(TaskInfo {
            id: result
                .get("id")
                .and_then(|v| v.as_str())
                .or_else(|| result.get("dag_id").and_then(|v| v.as_str()))
                .unwrap_or(&task_id)
                .to_string(),
            agent_id: result
                .get("agent_id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            name: result
                .get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            type_: result
                .get("type")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            status: result
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("pending")
                .to_string(),
            progress: result
                .get("progress")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as f32,
            created_at: result
                .get("created_at")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            updated_at: result
                .get("updated_at")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            result: result.get("result").cloned(),
            error: result
                .get("error")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
        }),
        Err(e) => {
            log::warn!("Backend unavailable for restart_task: {}", e);
            Err(format!("Failed to restart task: {}", e))
        }
    }
}

// ==================== Extended Agent Commands ====================

#[tauri::command]
pub async fn register_agent(
    agent_name: String,
    agent_type: String,
    description: Option<String>,
    state: State<'_, AppState>,
) -> Result<AgentInfo, String> {
    use crate::backend_client::AgentRegistration;

    // gateway 契约：a2a.register_agent {id, name, url?}，
    // agent_type / description 无对应参数，仅记日志不报错
    let name = agent_name.trim();
    if name.is_empty() {
        return Err("Agent name is required".to_string());
    }
    if !agent_type.is_empty() {
        log::warn!(
            "register_agent: agent_type '{}' ignored (a2a.register_agent 契约仅支持 id/name/url)",
            agent_type
        );
    }
    if let Some(desc) = &description {
        log::warn!(
            "register_agent: description '{}' ignored (a2a.register_agent 契约仅支持 id/name/url)",
            desc
        );
    }

    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let registration = AgentRegistration {
        id: format!("agent-{millis}"),
        name: name.to_string(),
        url: None,
    };

    match state.backend.register_agent(&registration).await {
        Ok(agent) => Ok(AgentInfo {
            id: agent.id,
            name: agent.name,
            r#type: agent.agent_type,
            status: agent.status,
            task_count: agent.task_count,
            last_active: agent.last_active,
            description: agent.description,
            capabilities: agent.capabilities,
            config: agent.config,
            created_at: agent.created_at,
        }),
        Err(e) => {
            log::warn!("Backend unavailable for register_agent: {}", e);
            Err(format!("Failed to register agent: {}", e))
        }
    }
}

// ==================== Settings Commands ====================

#[tauri::command]
pub async fn save_settings(
    settings: serde_json::Value,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let Some(obj) = settings.as_object() else {
        return Err("Settings payload must be a JSON object".to_string());
    };

    if let Some(url) = obj.get("gatewayUrl").and_then(|v| v.as_str()) {
        validate_url(url)?;
    }
    if let Some(timeout) = obj.get("timeoutSeconds").and_then(|v| v.as_u64()) {
        if timeout == 0 || timeout > 3600 {
            return Err("timeoutSeconds must be between 1 and 3600".to_string());
        }
    }

    for (key, value) in obj {
        let val_str = match value {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        state
            .backend
            .set_config(key, &val_str)
            .await
            .map_err(|e| format!("Failed to save setting '{}': {}", key, e))?;
        if key == "gatewayUrl" {
            let mut cfg = state.config.lock().map_err(|e| e.to_string())?;
            cfg.gateway_url = Some(val_str.trim_end_matches('/').to_string());
        } else if key == "timeoutSeconds" {
            if let Ok(t) = val_str.parse::<u64>() {
                let mut cfg = state.config.lock().map_err(|e| e.to_string())?;
                cfg.timeout_seconds = t;
            }
        } else if key == "apiKey" {
            let mut cfg = state.config.lock().map_err(|e| e.to_string())?;
            cfg.api_key = if val_str.trim().is_empty() {
                None
            } else {
                Some(val_str.trim().to_string())
            };
        }
    }
    log::info!("Settings saved");
    Ok(())
}

#[tauri::command]
pub async fn load_settings(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let mut settings = serde_json::Map::new();

    for key in &["language", "theme", "serviceMode", "gatewayUrl", "timeoutSeconds"] {
        if let Ok(entry) = state.backend.get_config(key).await {
            settings.insert(entry.key.clone(), serde_json::Value::String(entry.value));
        }
    }

    if !settings.contains_key("language") {
        settings.insert(
            "language".to_string(),
            serde_json::Value::String("zh".to_string()),
        );
    }
    if !settings.contains_key("theme") {
        settings.insert(
            "theme".to_string(),
            serde_json::Value::String("light".to_string()),
        );
    }
    if !settings.contains_key("serviceMode") {
        settings.insert(
            "serviceMode".to_string(),
            serde_json::Value::String("dev".to_string()),
        );
    }
    settings.insert(
        "gatewayUrl".to_string(),
        serde_json::Value::String(state.backend.get_gateway_url().await),
    );
    settings.insert(
        "timeoutSeconds".to_string(),
        serde_json::Value::String(state.backend.config_snapshot().await.timeout_seconds.to_string()),
    );

    Ok(serde_json::Value::Object(settings))
}

// ==================== Agent Lifecycle Commands ====================

fn discover_agent_cards(result: &serde_json::Value) -> Vec<&serde_json::Value> {
    result
        .as_array()
        .or_else(|| result.get("agents").and_then(|v| v.as_array()))
        .map(|items| items.iter().collect())
        .unwrap_or_default()
}

fn find_agent_card<'a>(result: &'a serde_json::Value, id: &str) -> Option<&'a serde_json::Value> {
    discover_agent_cards(result)
        .into_iter()
        .find(|a| a.get("id").and_then(|v| v.as_str()) == Some(id))
}

fn agent_register_body(
    card: &serde_json::Value,
    id: &str,
    name: &str,
) -> serde_json::Value {
    let mut body = serde_json::json!({ "id": id, "name": name });
    for key in ["url", "description", "version"] {
        if let Some(s) = card.get(key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
            body[key] = serde_json::Value::String(s.to_string());
        }
    }
    for key in ["protocol_version", "capabilities"] {
        if let Some(n) = card.get(key).and_then(|v| v.as_f64()) {
            body[key] = serde_json::json!(n);
        }
    }
    if let Some(available) = card.get("available").and_then(|v| v.as_bool()) {
        body["available"] = serde_json::json!(available);
    }
    body
}

#[tauri::command]
pub async fn start_agent(
    agent_id: String,
    state: State<'_, AppState>,
) -> Result<AgentInfo, String> {
    if agent_id.trim().is_empty() {
        return Err("agent_id is required".to_string());
    }
    let discovered = state
        .backend
        .send_jsonrpc("a2a.discover_agents", serde_json::json!({}))
        .await
        .map_err(|e| format!("Failed to start agent: {}", e))?;
    let card = find_agent_card(&discovered, &agent_id)
        .ok_or_else(|| format!("Agent not found: {}", agent_id))?
        .clone();
    let name = card
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(agent_id.as_str())
        .to_string();
    let mut body = agent_register_body(&card, &agent_id, &name);
    body["available"] = serde_json::json!(true);

    match state
        .backend
        .send_jsonrpc("a2a.register_agent", body)
        .await
    {
        Ok(result) => Ok(AgentInfo {
            id: result
                .get("id")
                .and_then(|v| v.as_str())
                .or_else(|| result.get("agent_id").and_then(|v| v.as_str()))
                .unwrap_or(agent_id.as_str())
                .to_string(),
            name: result
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(name.as_str())
                .to_string(),
            r#type: result
                .get("type")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            status: result
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("running")
                .to_string(),
            task_count: result
                .get("task_count")
                .and_then(|v| v.as_u64())
                .map(|c| c as u32),
            last_active: result
                .get("last_active")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            description: result
                .get("description")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            capabilities: result
                .get("capabilities")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                }),
            config: result.get("config").cloned(),
            created_at: result
                .get("created_at")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
        }),
        Err(e) => {
            log::warn!("Backend unavailable for start_agent: {}", e);
            Err(format!("Failed to start agent: {}", e))
        }
    }
}

#[tauri::command]
pub async fn stop_agent(agent_id: String, state: State<'_, AppState>) -> Result<AgentInfo, String> {
    // gateway 契约：a2a.unregister_agent {agent_id}（白名单无 agent.stop，
    // 以“注销/停止”语义实现停止）
    if agent_id.trim().is_empty() {
        return Err("agent_id is required".to_string());
    }
    let discovered = state
        .backend
        .send_jsonrpc("a2a.discover_agents", serde_json::json!({}))
        .await
        .map_err(|e| format!("Failed to stop agent: {}", e))?;
    let name = find_agent_card(&discovered, &agent_id)
        .and_then(|c| c.get("name").and_then(|v| v.as_str()))
        .filter(|s| !s.is_empty())
        .unwrap_or(agent_id.as_str())
        .to_string();
    let body = serde_json::json!({ "agent_id": agent_id });

    match state.backend.send_jsonrpc("a2a.unregister_agent", body).await {
        Ok(result) => {
            if result.get("unregistered").and_then(|v| v.as_bool()) == Some(false) {
                return Err(format!("Failed to stop agent: {}", agent_id));
            }
            Ok(AgentInfo {
            id: result
                .get("id")
                .and_then(|v| v.as_str())
                .or_else(|| result.get("agent_id").and_then(|v| v.as_str()))
                .unwrap_or(agent_id.as_str())
                .to_string(),
            name: result
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(name.as_str())
                .to_string(),
            r#type: result
                .get("type")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            status: result
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("stopped")
                .to_string(),
            task_count: result
                .get("task_count")
                .and_then(|v| v.as_u64())
                .map(|c| c as u32),
            last_active: result
                .get("last_active")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            description: result
                .get("description")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            capabilities: result
                .get("capabilities")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                }),
            config: result.get("config").cloned(),
            created_at: result
                .get("created_at")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            })
        }
        Err(e) => {
            log::warn!("Backend unavailable for stop_agent: {}", e);
            Err(format!("Failed to stop agent: {}", e))
        }
    }
}

#[tauri::command]
pub async fn get_agent_config(
    agent_id: String,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    // gateway 契约：a2a.discover_agents 返回已注册 agent，按 id 过滤取配置
    // （白名单无 agent.get_config）
    let result = state
        .backend
        .send_jsonrpc("a2a.discover_agents", serde_json::json!({}))
        .await
        .map_err(|e| {
            format!(
                "Gateway unavailable for get_agent_config: {}. Please ensure AgentRT Gateway is running.",
                e
            )
        })?;

    let items = result
        .as_array()
        .or_else(|| result.get("agents").and_then(|v| v.as_array()))
        .cloned()
        .unwrap_or_default();

    items
        .into_iter()
        .find(|a| a.get("id").and_then(|v| v.as_str()) == Some(agent_id.as_str()))
        .ok_or_else(|| format!("Agent not found: {}", agent_id))
}

#[tauri::command]
pub async fn update_agent_config(
    agent_id: String,
    config: serde_json::Value,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    // gateway 契约：a2a.register_agent {id, name, ...} 重新注册以更新卡片
    if agent_id.trim().is_empty() {
        return Err("agent_id is required".to_string());
    }
    let Some(obj) = config.as_object() else {
        return Err("Agent config must be a JSON object".to_string());
    };
    let discovered = state
        .backend
        .send_jsonrpc("a2a.discover_agents", serde_json::json!({}))
        .await
        .map_err(|e| format!("Gateway unavailable for update_agent_config: {}", e))?;
    let card = find_agent_card(&discovered, &agent_id)
        .ok_or_else(|| format!("Agent not found: {}", agent_id))?
        .clone();
    let current_name = card
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(agent_id.as_str())
        .to_string();
    let mut body = agent_register_body(&card, &agent_id, &current_name);
    let mut applied = false;
    for (key, value) in obj {
        match key.as_str() {
            "name" => {
                let Some(name) = value.as_str().filter(|s| !s.is_empty()) else {
                    return Err("name must be a non-empty string".to_string());
                };
                body["name"] = serde_json::Value::String(name.to_string());
                applied = true;
            }
            "url" | "description" | "version" => {
                let Some(text) = value.as_str() else {
                    return Err(format!("{} must be a string", key));
                };
                body[key.as_str()] = serde_json::Value::String(text.to_string());
                applied = true;
            }
            "protocol_version" | "capabilities" => {
                let Some(number) = value.as_f64() else {
                    return Err(format!("{} must be a number", key));
                };
                body[key.as_str()] = serde_json::json!(number);
                applied = true;
            }
            "available" => {
                let Some(flag) = value.as_bool() else {
                    return Err("available must be a boolean".to_string());
                };
                body["available"] = serde_json::json!(flag);
                applied = true;
            }
            other => {
                log::warn!("update_agent_config: unsupported field '{}' ignored", other);
            }
        }
    }
    if !applied {
        return Err(
            "No supported agent config fields (name/url/description/version/protocol_version/capabilities/available)"
                .to_string(),
        );
    }

    match state
        .backend
        .send_jsonrpc("a2a.register_agent", body)
        .await
    {
        Ok(result) => Ok(result),
        Err(e) => {
            log::warn!("Gateway unavailable for update_agent_config: {}", e);
            Err(format!(
                "Gateway unavailable for update_agent_config: {}. Please ensure AgentRT Gateway is running.",
                e
            ))
        }
    }
}

// ==================== File System Commands ====================

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct FileInfo {
    pub name: String,
    pub path: String,
    #[serde(rename = "isDir")]
    pub is_dir: bool,
    #[serde(rename = "sizeBytes")]
    pub size_bytes: u64,
    #[serde(rename = "modifiedAt")]
    pub modified_at: String,
    pub permissions: String,
}

#[tauri::command]
pub async fn list_directory(
    path: String,
    _state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    use std::fs;
    let validated = validate_path(&path)?;
    let dir =
        fs::read_dir(&validated).map_err(|e| format!("Cannot read directory {}: {}", path, e))?;
    let mut files = Vec::new();
    let mut total_size = 0u64;
    let mut file_count = 0usize;
    let mut dir_count = 0usize;

    for entry in dir.flatten() {
        let metadata = entry.metadata().map_err(|e| e.to_string())?;
        let name = entry.file_name().to_string_lossy().to_string();
        let is_dir = metadata.is_dir();
        if is_dir {
            dir_count += 1;
        } else {
            file_count += 1;
        }
        total_size += metadata.len();

        files.push(serde_json::json!({
            "name": name,
            "path": entry.path().to_string_lossy().to_string(),
            "isDir": is_dir,
            "sizeBytes": metadata.len(),
            "modifiedAt": metadata.modified()
                .ok()
                .map(|t| t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis())
                .unwrap_or(0),
            "permissions": "rw-r--r--"
        }));
    }

    Ok(serde_json::json!({
        "path": path,
        "files": files,
        "totalSize": total_size,
        "fileCount": file_count,
        "dirCount": dir_count
    }))
}

#[tauri::command]
pub async fn read_file(path: String, _state: State<'_, AppState>) -> Result<String, String> {
    use std::fs;
    let validated = validate_path(&path)?;
    fs::read_to_string(&validated).map_err(|e| format!("Failed to read file {}: {}", path, e))
}

#[tauri::command]
pub async fn write_file(
    path: String,
    content: String,
    _state: State<'_, AppState>,
) -> Result<(), String> {
    use std::fs;
    let validated = validate_path(&path)?;
    if let Some(parent) = validated.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {:?}: {}", parent, e))?;
    }
    fs::write(&validated, &content).map_err(|e| format!("Failed to write file {}: {}", path, e))
}

#[tauri::command]
pub async fn delete_file(path: String, _state: State<'_, AppState>) -> Result<(), String> {
    use std::fs;
    let validated = validate_path(&path)?;
    if validated.is_dir() {
        fs::remove_dir_all(&validated)
    } else {
        fs::remove_file(&validated)
    }
    .map_err(|e| format!("Failed to delete {}: {}", path, e))
}

#[tauri::command]
pub async fn copy_file(
    src: String,
    dst: String,
    _state: State<'_, AppState>,
) -> Result<(), String> {
    use std::fs;
    let src_validated = validate_path(&src)?;
    let dst_validated = validate_path(&dst)?;
    if src_validated.is_dir() {
        copy_dir_all(
            src_validated.to_str().ok_or("Invalid source path")?,
            dst_validated.to_str().ok_or("Invalid destination path")?,
        )
        .map_err(|e| format!("Failed to copy {} → {}: {}", src, dst, e))
    } else {
        fs::copy(&src_validated, &dst_validated)
            .map(|_| ())
            .map_err(|e| format!("Failed to copy {} → {}: {}", src, dst, e))
    }
}

fn copy_dir_all(src: &str, dst: &str) -> std::io::Result<()> {
    use std::fs;
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path_buf = entry.path();
        let target_path = std::path::Path::new(dst).join(entry.file_name());
        if src_path_buf.is_dir() {
            let src_path = src_path_buf.to_str().ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Invalid UTF-8 in source path",
                )
            })?;
            let dst_path = target_path.to_str().ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Invalid UTF-8 in target path",
                )
            })?;
            copy_dir_all(src_path, dst_path)?;
        } else {
            fs::copy(&src_path_buf, &target_path)?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn move_file(
    src: String,
    dst: String,
    _state: State<'_, AppState>,
) -> Result<(), String> {
    use std::fs;
    let src_validated = validate_path(&src)?;
    let dst_validated = validate_path(&dst)?;
    fs::rename(&src_validated, &dst_validated)
        .map_err(|e| format!("Failed to move {} → {}: {}", src, dst, e))
}

#[tauri::command]
pub async fn create_directory(path: String, _state: State<'_, AppState>) -> Result<(), String> {
    use std::fs;
    let validated = validate_path(&path)?;
    fs::create_dir_all(&validated)
        .map_err(|e| format!("Failed to create directory {}: {}", path, e))
}

// ==================== Process Management Commands ====================

#[tauri::command]
pub async fn list_processes(_state: State<'_, AppState>) -> Result<Vec<serde_json::Value>, String> {
    let mut processes = Vec::new();
    let mut sys = sysinfo::System::new_all();
    sys.refresh_processes();

    for (pid, process) in sys.processes() {
        processes.push(serde_json::json!({
            "pid": pid.as_u32(),
            "name": process.name().to_string(),
            "cpuPercent": process.cpu_usage(),
            "memoryMb": process.memory() / (1024 * 1024),
            "status": format!("{:?}", process.status()).to_lowercase(),
            "command": process.cmd().join(" "),
            "startedAt": process.start_time()
        }));
    }

    processes.sort_by(|a, b| {
        a["cpuPercent"]
            .as_f64()
            .partial_cmp(&b["cpuPercent"].as_f64())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    processes.truncate(50);
    Ok(processes)
}

#[tauri::command]
pub async fn kill_process(
    pid: u32,
    force: bool,
    _state: State<'_, AppState>,
) -> Result<(), String> {
    use sysinfo::{Pid, System};

    let own_pid = std::process::id();
    if pid == own_pid {
        return Err("Cannot kill the application's own process".to_string());
    }
    if pid == 1 {
        return Err("Cannot kill PID 1 (init process)".to_string());
    }

    let mut sys = System::new();
    sys.refresh_processes();

    let pid_val = Pid::from_u32(pid);
    match sys.process(pid_val) {
        Some(process) => {
            if force {
                process.kill_with(sysinfo::Signal::Kill);
            } else {
                process.kill();
            }
            log::info!("Killed process {} (force={})", pid, force);
            Ok(())
        }
        None => Err(format!("Process with PID {} not found", pid)),
    }
}

#[tauri::command]
pub async fn get_process_info(
    pid: u32,
    _state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    use sysinfo::{Pid, System};
    let mut sys = System::new();
    sys.refresh_processes();

    let pid_val = Pid::from_u32(pid);
    sys.process(pid_val)
        .map(|p| {
            serde_json::json!({
                "pid": pid,
                "name": p.name().to_string(),
                "cpuPercent": p.cpu_usage(),
                "memoryMb": p.memory() / (1024 * 1024),
                "status": format!("{:?}", p.status()).to_lowercase(),
                "command": p.cmd().join(" "),
                "startedAt": p.start_time()
            })
        })
        .ok_or_else(|| format!("Process {} not found", pid))
}

// ==================== Network Diagnostics Commands ====================

#[tauri::command]
pub async fn get_network_interfaces(
    _state: State<'_, AppState>,
) -> Result<Vec<serde_json::Value>, String> {
    let mut interfaces = Vec::new();
    let networks = sysinfo::Networks::new_with_refreshed_list();

    for (name, data) in &networks {
        interfaces.push(serde_json::json!({
            "name": name.to_string(),
            "mac": data.mac_address().to_string(),
            "isUp": true,
            "bytesSent": data.transmitted(),
            "bytesRecv": data.received()
        }));
    }

    Ok(interfaces)
}

#[tauri::command]
pub async fn check_port(
    host: String,
    port: u16,
    timeout_ms: Option<u64>,
    _state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let timeout = std::time::Duration::from_millis(timeout_ms.unwrap_or(3000));
    let addr = format!("{}:{}", host, port);

    match tokio::time::timeout(timeout, tokio::net::TcpStream::connect(&addr)).await {
        Ok(Ok(_)) => Ok(serde_json::json!({
            "port": port, "host": host, "open": true,
            "service": ""
        })),
        Ok(Err(e)) => Ok(serde_json::json!({
            "port": port, "host": host, "open": false,
            "error": e.to_string()
        })),
        Err(_) => Ok(serde_json::json!({
            "port": port, "host": host, "open": false,
            "error": "Connection timed out"
        })),
    }
}

#[tauri::command]
pub async fn ping(
    host: String,
    count: Option<u32>,
    _state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let count = count.unwrap_or(4);
    let mut received = 0u32;
    let mut total_latency = 0u64;

    for _ in 0..count {
        let start = std::time::Instant::now();
        let timeout = std::time::Duration::from_millis(1000);
        let addr = format!("{}:80", host);
        if let Ok(Ok(_)) =
            tokio::time::timeout(timeout, tokio::net::TcpStream::connect(&addr)).await
        {
            received += 1;
            total_latency += start.elapsed().as_millis() as u64;
        }
    }

    let loss_pct = ((count - received) as f64 / count as f64 * 100.0 * 100.0).round() / 100.0;
    let avg_latency = if received > 0 {
        total_latency / received as u64
    } else {
        0
    };

    Ok(serde_json::json!({
        "host": host, "packetsSent": count, "packetsReceived": received,
        "packetLossPercent": loss_pct, "avgLatencyMs": avg_latency
    }))
}

#[tauri::command]
pub async fn dns_lookup(
    hostname: String,
    _state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    use std::net::ToSocketAddrs;
    let hostname_clone = hostname.clone();
    match (hostname_clone + ":80").to_socket_addrs() {
        Ok(addrs) => {
            let ips: Vec<String> = addrs.map(|a| a.ip().to_string()).collect();
            Ok(serde_json::json!({ "hostname": hostname, "addresses": ips }))
        }
        Err(e) => Err(format!("DNS lookup failed for {}: {}", hostname, e)),
    }
}

// ==================== System Monitor Command ====================

#[tauri::command]
pub async fn system_monitor(_state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let mut sys = sysinfo::System::new_all();
    sys.refresh_cpu_usage();
    sys.refresh_memory();

    let cpu_usage = sys.global_cpu_info().cpu_usage();
    let cores: Vec<serde_json::Value> = sys
        .cpus()
        .iter()
        .enumerate()
        .map(|(i, c)| serde_json::json!({"coreId": i, "usage": c.cpu_usage()}))
        .collect();

    let total_mem = sys.total_memory();
    let used_mem = sys.used_memory();
    let free_mem = sys.available_memory();

    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut disk_total = 0u64;
    let mut disk_used = 0u64;
    for disk in &disks {
        disk_total += disk.total_space();
        disk_used += disk.total_space() - disk.available_space();
    }

    let networks = sysinfo::Networks::new_with_refreshed_list();
    let mut net_ifaces = Vec::new();
    for (name, data) in &networks {
        net_ifaces.push(serde_json::json!({
            "name": name.to_string(),
            "mac": data.mac_address().to_string(),
            "isUp": true,
            "bytesSent": data.transmitted(),
            "bytesRecv": data.received()
        }));
    }

    Ok(serde_json::json!({
        "cpu": {"usagePercent": cpu_usage, "cores": cores},
        "memory": {"totalGb": total_mem as f64 / 1073741824.0, "usedGb": used_mem as f64 / 1073741824.0, "freeGb": free_mem as f64 / 1073741824.0, "percent": (used_mem as f64 / total_mem as f64 * 10000.0).round() / 100.0},
        "disk": {"totalGb": disk_total as f64 / 1073741824.0, "usedGb": disk_used as f64 / 1073741824.0, "freeGb": (disk_total - disk_used) as f64 / 1073741824.0, "percent": if disk_total > 0 {(disk_used as f64 / disk_total as f64 * 10000.0).round() / 100.0} else { 0.0 }},
        "network": net_ifaces,
        "uptimeSeconds": sysinfo::System::uptime()
    }))
}
