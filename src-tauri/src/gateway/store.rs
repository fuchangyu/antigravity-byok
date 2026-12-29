use crate::gateway::config::{data_dir, db_path};
use crate::gateway::model_config::{
    is_local_url, normalize_api_format, normalize_base_url, normalize_effort,
    provider_for_format, reserved_extra_key,
};
use crate::gateway::security;
use chrono::{SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::Cursor;
use std::sync::{Mutex, OnceLock, PoisonError};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelConfig {
    pub id: String,
    pub name: String,
    pub enum_id: i64,
    pub display_name: String,
    pub provider: String,
    pub api_format: String,
    pub base_url: String,
    pub api_key: String,
    pub model_id: String,
    pub context_window: i64,
    pub max_output_tokens: i64,
    pub supports_images: bool,
    pub supports_tools: bool,
    pub supports_thinking: bool,
    pub reasoning_effort: String,
    pub custom_headers: Value,
    pub extra_body: Value,
    pub enabled: bool,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
    pub use_full_url: bool,
    pub tooltip: String,
    pub group_name: String,
    pub custom_headers_enabled: bool,
    pub extra_body_enabled: bool,
    pub thinking_effort: String,
    pub thinking_budget_tokens: i64,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInput {
    /// Existing model id, used only by connectivity/discovery probes to reuse
    /// the stored API key when the editor leaves the key field blank.
    #[serde(default, alias = "model_hash", alias = "modelHash")]
    pub id: Option<String>,
    #[serde(default, alias = "display_name")]
    pub display_name: Option<String>,
    #[serde(default, alias = "model_id")]
    pub model_id: Option<String>,
    #[serde(default, alias = "api_format")]
    pub api_format: Option<String>,
    #[serde(default, alias = "base_url")]
    pub base_url: Option<String>,
    #[serde(default, alias = "use_full_url")]
    pub use_full_url: Option<bool>,
    #[serde(default, alias = "api_key")]
    pub api_key: Option<String>,
    #[serde(default, alias = "provider")]
    pub provider: Option<String>,
    #[serde(default, alias = "name")]
    pub name: Option<String>,
    #[serde(default, alias = "tooltip_data", alias = "tooltipData")]
    pub tooltip: Option<String>,
    #[serde(default, alias = "group_name")]
    pub group_name: Option<String>,
    #[serde(default, alias = "context_window")]
    pub context_window: Option<i64>,
    #[serde(default, alias = "max_output_tokens")]
    pub max_output_tokens: Option<i64>,
    #[serde(default, alias = "supports_images")]
    pub supports_images: Option<bool>,
    #[serde(default, alias = "supports_tools")]
    pub supports_tools: Option<bool>,
    #[serde(default, alias = "supports_thinking")]
    pub supports_thinking: Option<bool>,
    #[serde(default, alias = "reasoning_effort")]
    pub reasoning_effort: Option<String>,
    #[serde(default, alias = "custom_headers")]
    pub custom_headers: Option<Value>,
    #[serde(default, alias = "custom_headers_enabled")]
    pub custom_headers_enabled: Option<bool>,
    #[serde(
        default,
        alias = "extra_body",
        alias = "extraParams",
        alias = "extra_params"
    )]
    pub extra_body: Option<Value>,
    #[serde(
        default,
        alias = "extra_body_enabled",
        alias = "extra_params_enabled",
        alias = "extraParamsEnabled"
    )]
    pub extra_body_enabled: Option<bool>,
    #[serde(
        default,
        alias = "thinking_effort",
        alias = "anthropic_thinking_effort",
        alias = "anthropicThinkingEffort"
    )]
    pub thinking_effort: Option<String>,
    #[serde(
        default,
        alias = "thinking_budget_tokens",
        alias = "anthropic_thinking_budget_tokens",
        alias = "anthropicThinkingBudgetTokens"
    )]
    pub thinking_budget_tokens: Option<i64>,
    #[serde(default, alias = "enabled")]
    pub enabled: Option<bool>,
    #[serde(default, alias = "sortOrder", alias = "sort_order")]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallRecord {
    pub id: i64,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub status: i64,
    pub stream: bool,
    pub ttft_ms: Option<i64>,
    pub duration_ms: Option<i64>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub error: Option<String>,
    pub created_at: String,
    pub has_detail: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallDetail {
    #[serde(flatten)]
    pub call: CallRecord,
    pub request_data: Option<Value>,
    pub response_data: Option<Value>,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct NewCall {
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub status: i64,
    pub stream: bool,
    pub ttft_ms: Option<i64>,
    pub duration_ms: Option<i64>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub error: Option<String>,
    /// JSON input saved only while detailed mode is enabled.
    pub request_data: Option<String>,
    /// JSON output saved only while detailed mode is enabled.
    pub response_data: Option<String>,
}

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();
static DB_KEY: OnceLock<[u8; 32]> = OnceLock::new();

pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

const MODEL_COLUMNS: [&str; 28] = [
    "id",
    "name",
    "enum_id",
    "display_name",
    "provider",
    "api_format",
    "base_url",
    "api_key",
    "model_id",
    "context_window",
    "max_output_tokens",
    "supports_images",
    "supports_tools",
    "supports_thinking",
    "reasoning_effort",
    "custom_headers",
    "extra_body",
    "enabled",
    "sort_order",
    "created_at",
    "updated_at",
    "use_full_url",
    "tooltip",
    "group_name",
    "custom_headers_enabled",
    "extra_body_enabled",
    "thinking_effort",
    "thinking_budget_tokens",
];

const CREATE_MODELS_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS models (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  enum_id INTEGER NOT NULL UNIQUE,
  display_name TEXT NOT NULL,
  provider TEXT NOT NULL,
  api_format TEXT NOT NULL,
  base_url TEXT NOT NULL,
  api_key TEXT NOT NULL DEFAULT '',
  model_id TEXT NOT NULL,
  context_window INTEGER NOT NULL DEFAULT 1048576,
  max_output_tokens INTEGER NOT NULL DEFAULT 131072,
  supports_images INTEGER NOT NULL DEFAULT 0,
  supports_tools INTEGER NOT NULL DEFAULT 1,
  supports_thinking INTEGER NOT NULL DEFAULT 0,
  reasoning_effort TEXT NOT NULL DEFAULT '',
  custom_headers TEXT NOT NULL DEFAULT '{}',
  extra_body TEXT NOT NULL DEFAULT '{}',
  enabled INTEGER NOT NULL DEFAULT 1,
  sort_order INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  use_full_url INTEGER NOT NULL DEFAULT 0,
  tooltip TEXT NOT NULL DEFAULT '',
  group_name TEXT NOT NULL DEFAULT '',
  custom_headers_enabled INTEGER NOT NULL DEFAULT 1,
  extra_body_enabled INTEGER NOT NULL DEFAULT 1,
  thinking_effort TEXT NOT NULL DEFAULT '',
  thinking_budget_tokens INTEGER NOT NULL DEFAULT 0
);
"#;

/// Columns added after the first SQLite schema; existing databases are
/// migrated in place on startup without losing configured models.
const MODEL_MIGRATIONS: [(&str, &str); 7] = [
    ("use_full_url", "INTEGER NOT NULL DEFAULT 0"),
    ("tooltip", "TEXT NOT NULL DEFAULT ''"),
    ("group_name", "TEXT NOT NULL DEFAULT ''"),
    ("custom_headers_enabled", "INTEGER NOT NULL DEFAULT 1"),
    ("extra_body_enabled", "INTEGER NOT NULL DEFAULT 1"),
    ("thinking_effort", "TEXT NOT NULL DEFAULT ''"),
    ("thinking_budget_tokens", "INTEGER NOT NULL DEFAULT 0"),
];

fn migrate_models(db: &Connection) -> Result<(), String> {
    let mut stmt = db
        .prepare("PRAGMA table_info(models)")
        .map_err(|e| e.to_string())?;
    let existing: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    drop(stmt);
    for (column, ddl) in MODEL_MIGRATIONS {
        if !existing.iter().any(|name| name == column) {
            db.execute(
                &format!("ALTER TABLE models ADD COLUMN {column} {ddl}"),
                [],
            )
            .map_err(|e| format!("迁移 models 表失败（{column}）：{e}"))?;
        }
    }
    Ok(())
}

fn persist_db(db: &Connection) -> Result<(), String> {
    let key = DB_KEY
        .get()
        .ok_or_else(|| "本地数据库密钥尚未初始化".to_string())?;
    let data = db
        .serialize("main")
        .map_err(|e| format!("序列化本地数据库失败：{e}"))?;
    let encrypted = security::encrypt_db(key, &data)?;
    drop(data);
    security::write_private_file(&db_path(), &encrypted)
}

fn migrate_plaintext_database(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let old = Connection::open(path).map_err(|e| format!("打开旧版数据库失败：{e}"))?;
    let _ = old.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    let tmp = data_dir().join("byok.migrate.tmp");
    let _ = fs::remove_file(&tmp);
    old.execute(
        "VACUUM INTO ?1",
        params![tmp.to_string_lossy().to_string()],
    )
    .map_err(|e| format!("迁移旧版数据库失败：{e}"))?;
    drop(old);
    let bytes = fs::read(&tmp).map_err(|e| format!("读取迁移后的数据库失败：{e}"))?;
    let _ = fs::remove_file(&tmp);
    let _ = fs::remove_file(format!("{}-wal", path.display()));
    let _ = fs::remove_file(format!("{}-shm", path.display()));
    Ok(bytes)
}

fn deserialize_in_memory(plain: &[u8]) -> Result<Connection, String> {
    let mut db = Connection::open_in_memory().map_err(|e| e.to_string())?;
    db.deserialize_read_exact("main", Cursor::new(plain), plain.len(), false)
        .map_err(|e| format!("解密后的本地数据库无法加载：{e}"))?;
    Ok(db)
}

fn migrate_calls(db: &Connection) -> Result<(), String> {
    let mut stmt = db
        .prepare("PRAGMA table_info(calls)")
        .map_err(|e| e.to_string())?;
    let existing: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    drop(stmt);
    for column in ["request_data", "response_data"] {
        if !existing.iter().any(|name| name == column) {
            db.execute(&format!("ALTER TABLE calls ADD COLUMN {column} TEXT"), [])
                .map_err(|e| format!("迁移 calls 表失败（{column}）：{e}"))?;
        }
    }
    Ok(())
}

fn open_database() -> Result<Connection, String> {
    fs::create_dir_all(data_dir()).map_err(|e| format!("创建数据目录失败：{e}"))?;
    let key = security::load_or_create_key()?;
    let _ = DB_KEY.set(key);
    let path = db_path();
    let db = if path.exists() {
        let raw = fs::read(&path).map_err(|e| format!("读取本地数据库失败：{e}"))?;
        let plain = if security::is_encrypted(&raw) {
            security::decrypt_db(&key, &raw)?
        } else if security::is_plaintext_sqlite(&raw) {
            // Upgrade a pre-encryption database in place: snapshot it, then
            // the encrypted file is written atomically below.
            migrate_plaintext_database(&path)?
        } else {
            return Err("本地数据库文件格式无法识别，请检查 byok.db".to_string());
        };
        deserialize_in_memory(&plain)?
    } else {
        Connection::open_in_memory().map_err(|e| e.to_string())?
    };
    db.execute_batch(CREATE_MODELS_SQL)
        .map_err(|e| format!("初始化 models 表失败：{e}"))?;
    migrate_models(&db)?;
    db.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS calls (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          model_id TEXT,
          model_name TEXT,
          status INTEGER,
          stream INTEGER,
          ttft_ms INTEGER,
          duration_ms INTEGER,
          prompt_tokens INTEGER,
          completion_tokens INTEGER,
          error TEXT,
          request_data TEXT,
          response_data TEXT,
          created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS integration (
          key TEXT PRIMARY KEY,
          value TEXT
        );
        CREATE TABLE IF NOT EXISTS settings (
          key TEXT PRIMARY KEY,
          value TEXT NOT NULL
        );
        "#,
    )
    .map_err(|e| format!("初始化本地数据库失败：{e}"))?;
    migrate_calls(&db)?;
    persist_db(&db)?;
    Ok(db)
}

fn conn<'a>() -> Result<std::sync::MutexGuard<'a, Connection>, String> {
    let mutex = DB.get_or_init(|| {
        let db = open_database().expect("open encrypted byok.db");
        Mutex::new(db)
    });
    Ok(mutex.lock().unwrap_or_else(PoisonError::into_inner))
}

fn parse_json_object(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| json!({}))
}

fn row_to_model(row: &rusqlite::Row<'_>) -> rusqlite::Result<ModelConfig> {
    let custom_headers: String = row.get(15)?;
    let extra_body: String = row.get(16)?;
    Ok(ModelConfig {
        id: row.get(0)?,
        name: row.get(1)?,
        enum_id: row.get(2)?,
        display_name: row.get(3)?,
        provider: row.get(4)?,
        api_format: row.get(5)?,
        base_url: row.get(6)?,
        api_key: row.get(7)?,
        model_id: row.get(8)?,
        context_window: row.get(9)?,
        max_output_tokens: row.get(10)?,
        supports_images: row.get::<_, i64>(11)? != 0,
        supports_tools: row.get::<_, i64>(12)? != 0,
        supports_thinking: row.get::<_, i64>(13)? != 0,
        reasoning_effort: row.get(14)?,
        custom_headers: parse_json_object(&custom_headers),
        extra_body: parse_json_object(&extra_body),
        enabled: row.get::<_, i64>(17)? != 0,
        sort_order: row.get(18)?,
        created_at: row.get(19)?,
        updated_at: row.get(20)?,
        use_full_url: row.get::<_, i64>(21)? != 0,
        tooltip: row.get(22)?,
        group_name: row.get(23)?,
        custom_headers_enabled: row.get::<_, i64>(24)? != 0,
        extra_body_enabled: row.get::<_, i64>(25)? != 0,
        thinking_effort: row.get(26)?,
        thinking_budget_tokens: row.get(27)?,
    })
}

const MODEL_SELECT: &str = "SELECT id, name, enum_id, display_name, provider, api_format, base_url, api_key, model_id, context_window, max_output_tokens, supports_images, supports_tools, supports_thinking, reasoning_effort, custom_headers, extra_body, enabled, sort_order, created_at, updated_at, use_full_url, tooltip, group_name, custom_headers_enabled, extra_body_enabled, thinking_effort, thinking_budget_tokens FROM models";

pub fn list_models() -> Result<Vec<ModelConfig>, String> {
    let db = conn()?;
    let mut stmt = db
        .prepare(&format!("{} ORDER BY sort_order, created_at", MODEL_SELECT))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], row_to_model)
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

fn model_by_id(db: &Connection, id: &str) -> Result<Option<ModelConfig>, String> {
    db.query_row(
        &format!("{} WHERE id = ?1 OR name = ?1", MODEL_SELECT),
        [id],
        row_to_model,
    )
    .optional()
    .map_err(|e| e.to_string())
}

pub fn get_model(id: &str) -> Result<Option<ModelConfig>, String> {
    let db = conn()?;
    model_by_id(&db, id)
}

pub fn get_model_by_name(name: &str) -> Result<Option<ModelConfig>, String> {
    let clean = name.trim_start_matches("models/");
    get_model(clean)
}

pub fn get_model_by_enum_id(enum_id: i64) -> Result<Option<ModelConfig>, String> {
    let db = conn()?;
    db.query_row(
        &format!("{} WHERE enum_id = ?1", MODEL_SELECT),
        [enum_id],
        row_to_model,
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn slug(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= max {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "model".to_string()
    } else {
        trimmed
    }
}

fn random_suffix() -> String {
    use rand::Rng;
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::rng();
    (0..6)
        .map(|_| CHARS[rng.random_range(0..CHARS.len())] as char)
        .collect()
}

fn default_format(provider: &str) -> &'static str {
    match provider {
        "anthropic" => "messages",
        "gemini" => "generateContent",
        _ => "chat",
    }
}

fn validate_headers(value: &Value) -> Result<Value, String> {
    let object = match value {
        Value::Object(map) => map,
        Value::Null => return Ok(json!({})),
        _ => return Err("自定义 Headers 必须是 JSON 对象".to_string()),
    };
    for (name, value) in object {
        if name.trim().is_empty() {
            return Err("自定义 Headers 的名称不能为空".to_string());
        }
        if !value.is_string() {
            return Err(format!("自定义 Headers 的值必须都是字符串（{name}）"));
        }
    }
    Ok(Value::Object(object.clone()))
}

fn validate_extra_body(value: &Value) -> Result<Value, String> {
    let object = match value {
        Value::Object(map) => map,
        Value::Null => return Ok(json!({})),
        _ => return Err("额外请求参数必须是 JSON 对象".to_string()),
    };
    if let Some(key) = object.keys().find(|key| reserved_extra_key(key)) {
        return Err(format!(
            "额外请求参数不能覆盖网关管理的字段：{key}（model / stream / messages / input / tools / system / instructions）"
        ));
    }
    Ok(Value::Object(object.clone()))
}

/// Validate and normalize a full model configuration. `require_model_id` is
/// false only for connectivity/discovery probes where the model id is optional.
/// `strict` enforces the required-field rules used when saving a model.
fn normalize_model(
    mut model: ModelConfig,
    require_model_id: bool,
    strict: bool,
) -> Result<ModelConfig, String> {
    model.api_format = normalize_api_format(&model.api_format)?;
    model.provider = model.provider.trim().to_string();
    if model.provider.is_empty() {
        model.provider = provider_for_format(&model.api_format).to_string();
    }
    model.base_url = normalize_base_url(&model.base_url)?;
    model.model_id = model.model_id.trim().to_string();
    if require_model_id && model.model_id.is_empty() {
        return Err("请填写模型 ID".to_string());
    }
    model.display_name = model.display_name.trim().to_string();
    if model.display_name.is_empty() {
        if strict {
            return Err("请填写显示名称".to_string());
        }
        model.display_name = if model.model_id.is_empty() {
            "未命名模型".to_string()
        } else {
            model.model_id.clone()
        };
    }
    model.api_key = model.api_key.trim().to_string();
    if strict && model.api_key.is_empty() && !is_local_url(&model.base_url) {
        return Err("请填写 API Key（本地服务地址除外）".to_string());
    }
    model.tooltip = model.tooltip.trim().to_string();
    model.group_name = model.group_name.trim().to_string();
    if model.context_window <= 0 {
        return Err("上下文窗口必须为大于 0 的整数".to_string());
    }
    if model.max_output_tokens <= 0 {
        return Err("最大输出 Token 必须为大于 0 的整数".to_string());
    }
    if model.thinking_budget_tokens < 0 {
        return Err("思考预算 Token 不能为负数".to_string());
    }
    match model.api_format.as_str() {
        "chat" | "responses" => {
            model.reasoning_effort = normalize_effort(&model.reasoning_effort, "推理强度")?;
            model.thinking_effort = String::new();
            model.thinking_budget_tokens = 0;
        }
        "messages" => {
            model.thinking_effort = normalize_effort(&model.thinking_effort, "思考强度")?;
            model.reasoning_effort = String::new();
        }
        "generateContent" => {
            model.reasoning_effort = normalize_effort(&model.reasoning_effort, "推理强度")?;
            model.thinking_effort = String::new();
            model.thinking_budget_tokens = 0;
        }
        _ => {
            model.reasoning_effort = String::new();
            model.thinking_effort = String::new();
            model.thinking_budget_tokens = 0;
        }
    }
    model.custom_headers = validate_headers(&model.custom_headers)?;
    model.extra_body = validate_extra_body(&model.extra_body)?;
    Ok(model)
}

/// Masked API key preview exposed by list/detail endpoints (never the raw key).
pub fn mask_key(key: &str) -> String {
    let clean = key.trim();
    if clean.is_empty() {
        return String::new();
    }
    let count = clean.chars().count();
    if count <= 4 {
        return "••••".to_string();
    }
    let tail: String = clean.chars().skip(count - 4).collect();
    format!("••••{tail}")
}

impl ModelInput {
    /// Build an in-memory model config for connectivity tests or discovery
    /// without persisting it.
    pub fn into_temp_model(self, require_model_id: bool) -> Result<ModelConfig, String> {
        let existing_id = self.id.clone();
        let provider = self.provider.unwrap_or_default();
        let api_format = self
            .api_format
            .filter(|f| !f.trim().is_empty())
            .unwrap_or_else(|| default_format(&provider).to_string());
        let now = now_iso();
        let mut model = ModelConfig {
            id: "temp".to_string(),
            name: "temp".to_string(),
            enum_id: 0,
            display_name: self.display_name.unwrap_or_default(),
            provider,
            api_format,
            base_url: self.base_url.unwrap_or_default(),
            api_key: self.api_key.unwrap_or_default(),
            model_id: self.model_id.unwrap_or_default(),
            context_window: self.context_window.unwrap_or(1048576),
            max_output_tokens: self.max_output_tokens.unwrap_or(131072),
            supports_images: self.supports_images.unwrap_or(false),
            supports_tools: self.supports_tools.unwrap_or(true),
            supports_thinking: self.supports_thinking.unwrap_or(false),
            reasoning_effort: self.reasoning_effort.unwrap_or_default(),
            custom_headers: self.custom_headers.unwrap_or_else(|| json!({})),
            custom_headers_enabled: self.custom_headers_enabled.unwrap_or(true),
            extra_body: self.extra_body.unwrap_or_else(|| json!({})),
            extra_body_enabled: self.extra_body_enabled.unwrap_or(true),
            thinking_effort: self.thinking_effort.unwrap_or_default(),
            thinking_budget_tokens: self.thinking_budget_tokens.unwrap_or(0),
            use_full_url: self.use_full_url.unwrap_or(false),
            tooltip: self.tooltip.unwrap_or_default(),
            group_name: self.group_name.unwrap_or_default(),
            enabled: true,
            sort_order: 0,
            created_at: now.clone(),
            updated_at: now,
        };
        // The list/detail APIs never return raw API keys. When the editor
        // probes an existing model with a blank key field, reuse the stored
        // secret server-side without ever exposing it to the frontend.
        if model.api_key.trim().is_empty() {
            if let Some(id) = existing_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
            {
                let db = conn()?;
                if let Some(existing) = model_by_id(&db, id)? {
                    model.api_key = existing.api_key;
                }
            }
        }
        normalize_model(model, require_model_id, false)
    }
}

fn merge_input(mut model: ModelConfig, input: ModelInput) -> ModelConfig {
    if let Some(v) = input.display_name {
        model.display_name = v;
    }
    if let Some(v) = input.model_id {
        model.model_id = v;
    }
    let format_changed = match &input.api_format {
        Some(v) => {
            let changed = v.trim() != model.api_format;
            model.api_format = v.clone();
            changed
        }
        None => false,
    };
    if let Some(v) = input.base_url {
        model.base_url = v;
    }
    if let Some(v) = input.use_full_url {
        model.use_full_url = v;
    }
    // Blank API keys in update requests keep the stored secret (the list API
    // never returns raw keys back to the editor).
    if let Some(v) = input.api_key {
        if !v.trim().is_empty() {
            model.api_key = v;
        }
    }
    match input.provider {
        Some(v) if !v.trim().is_empty() => model.provider = v,
        _ if format_changed => model.provider = provider_for_format(&model.api_format).to_string(),
        _ => {}
    }
    if let Some(v) = input.name {
        model.name = v;
    }
    if let Some(v) = input.tooltip {
        model.tooltip = v;
    }
    if let Some(v) = input.group_name {
        model.group_name = v;
    }
    if let Some(v) = input.context_window {
        model.context_window = v;
    }
    if let Some(v) = input.max_output_tokens {
        model.max_output_tokens = v;
    }
    if let Some(v) = input.supports_images {
        model.supports_images = v;
    }
    if let Some(v) = input.supports_tools {
        model.supports_tools = v;
    }
    if let Some(v) = input.supports_thinking {
        model.supports_thinking = v;
    }
    if let Some(v) = input.reasoning_effort {
        model.reasoning_effort = v;
    }
    if let Some(v) = input.custom_headers {
        model.custom_headers = v;
    }
    if let Some(v) = input.custom_headers_enabled {
        model.custom_headers_enabled = v;
    }
    if let Some(v) = input.extra_body {
        model.extra_body = v;
    }
    if let Some(v) = input.extra_body_enabled {
        model.extra_body_enabled = v;
    }
    if let Some(v) = input.thinking_effort {
        model.thinking_effort = v;
    }
    if let Some(v) = input.thinking_budget_tokens {
        model.thinking_budget_tokens = v;
    }
    if let Some(v) = input.enabled {
        model.enabled = v;
    }
    if let Some(v) = input.sort_order {
        model.sort_order = v;
    }
    model
}

fn insert_params(model: &ModelConfig) -> Vec<Box<dyn rusqlite::ToSql + '_>> {
    vec![
        Box::new(&model.id),
        Box::new(&model.name),
        Box::new(model.enum_id),
        Box::new(&model.display_name),
        Box::new(&model.provider),
        Box::new(&model.api_format),
        Box::new(&model.base_url),
        Box::new(&model.api_key),
        Box::new(&model.model_id),
        Box::new(model.context_window),
        Box::new(model.max_output_tokens),
        Box::new(model.supports_images as i64),
        Box::new(model.supports_tools as i64),
        Box::new(model.supports_thinking as i64),
        Box::new(&model.reasoning_effort),
        Box::new(serde_json::to_string(&model.custom_headers).unwrap_or_else(|_| "{}".into())),
        Box::new(serde_json::to_string(&model.extra_body).unwrap_or_else(|_| "{}".into())),
        Box::new(model.enabled as i64),
        Box::new(model.sort_order),
        Box::new(&model.created_at),
        Box::new(&model.updated_at),
        Box::new(model.use_full_url as i64),
        Box::new(&model.tooltip),
        Box::new(&model.group_name),
        Box::new(model.custom_headers_enabled as i64),
        Box::new(model.extra_body_enabled as i64),
        Box::new(&model.thinking_effort),
        Box::new(model.thinking_budget_tokens),
    ]
}

fn update_model_row(db: &Connection, next: &ModelConfig) -> Result<(), String> {
    db.execute(
        "UPDATE models SET name=?2, display_name=?4, provider=?5, api_format=?6, base_url=?7, api_key=?8, model_id=?9, context_window=?10, max_output_tokens=?11, supports_images=?12, supports_tools=?13, supports_thinking=?14, reasoning_effort=?15, custom_headers=?16, extra_body=?17, enabled=?18, sort_order=?19, updated_at=?21, use_full_url=?22, tooltip=?23, group_name=?24, custom_headers_enabled=?25, extra_body_enabled=?26, thinking_effort=?27, thinking_budget_tokens=?28 WHERE id=?1",
        rusqlite::params_from_iter(insert_params(next)),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn save_model(input: ModelInput, existing_id: Option<&str>) -> Result<ModelConfig, String> {
    let db = conn()?;
    let now = now_iso();
    if let Some(id) = existing_id {
        let current = model_by_id(&db, id)?.ok_or_else(|| "模型不存在".to_string())?;
        let mut next = normalize_model(merge_input(current, input), true, true)?;
        next.updated_at = now;
        update_model_row(&db, &next)?;
        let saved = model_by_id(&db, &next.id)?.ok_or_else(|| "模型不存在".to_string())?;
        persist_db(&db)?;
        return Ok(saved);
    }

    let max_sort: i64 = db
        .query_row("SELECT COALESCE(MAX(sort_order), -1) FROM models", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let mut input = input;
    if input.api_format.as_deref().map(str::trim).unwrap_or("").is_empty() {
        let provider = input.provider.as_deref().unwrap_or("");
        input.api_format = Some(default_format(provider).to_string());
    }
    let seed = empty_model_seed(max_sort + 1, &now);
    let model = normalize_model(merge_input(seed, input), true, true)?;
    let created = insert_new_model(&db, model)?;
    persist_db(&db)?;
    Ok(created)
}

fn empty_model_seed(sort_order: i64, now: &str) -> ModelConfig {
    ModelConfig {
        id: String::new(),
        name: String::new(),
        enum_id: 0,
        display_name: String::new(),
        provider: String::new(),
        api_format: String::new(),
        base_url: String::new(),
        api_key: String::new(),
        model_id: String::new(),
        context_window: 1048576,
        max_output_tokens: 131072,
        supports_images: false,
        supports_tools: true,
        supports_thinking: false,
        reasoning_effort: String::new(),
        custom_headers: json!({}),
        extra_body: json!({}),
        enabled: true,
        sort_order,
        created_at: now.to_string(),
        updated_at: now.to_string(),
        use_full_url: false,
        tooltip: String::new(),
        group_name: String::new(),
        custom_headers_enabled: true,
        extra_body_enabled: true,
        thinking_effort: String::new(),
        thinking_budget_tokens: 0,
    }
}

/// Assign a fresh identity and insert a validated model row.
fn insert_new_model(db: &Connection, mut model: ModelConfig) -> Result<ModelConfig, String> {
    let max_enum: i64 = db
        .query_row("SELECT COALESCE(MAX(enum_id), 999) FROM models", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    model.id = format!("{}-{}", slug(&model.model_id, 32), random_suffix());
    model.name = format!(
        "custom-{}-{}",
        slug(&model.model_id, 40),
        &model.id[model.id.len() - 6..]
    );
    model.enum_id = max_enum + 1;
    let placeholders = (1..=MODEL_COLUMNS.len())
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(",");
    db.execute(
        &format!(
            "INSERT INTO models ({}) VALUES ({placeholders})",
            MODEL_COLUMNS.join(",")
        ),
        rusqlite::params_from_iter(insert_params(&model)),
    )
    .map_err(|e| e.to_string())?;
    model_by_id(db, &model.id)?.ok_or_else(|| "创建模型失败".to_string())
}

/// Server-side duplicate so the stored API key never has to leave the backend.
pub fn duplicate_model(id: &str) -> Result<ModelConfig, String> {
    let db = conn()?;
    let original = model_by_id(&db, id)?.ok_or_else(|| "模型不存在".to_string())?;
    let existing: Vec<String> = {
        let mut stmt = db
            .prepare("SELECT display_name FROM models")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
    };
    let base = format!("{} 副本", original.display_name);
    let mut display_name = base.clone();
    let mut suffix = 2;
    while existing.iter().any(|name| name == &display_name) {
        display_name = format!("{base} {suffix}");
        suffix += 1;
    }
    let max_sort: i64 = db
        .query_row("SELECT COALESCE(MAX(sort_order), -1) FROM models", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let now = now_iso();
    let mut clone = original;
    clone.id = String::new();
    clone.name = String::new();
    clone.enum_id = 0;
    clone.display_name = display_name;
    clone.sort_order = max_sort + 1;
    clone.created_at = now.clone();
    clone.updated_at = now;
    let clone = normalize_model(clone, true, true)?;
    let copy = insert_new_model(&db, clone)?;
    persist_db(&db)?;
    Ok(copy)
}

/// Import a batch of models atomically. `replace` clears existing models first;
/// otherwise models matching the same model ID + base URL + protocol are updated
/// in place and new models are appended.
pub fn import_models(inputs: Vec<ModelInput>, replace: bool) -> Result<Vec<ModelConfig>, String> {
    let mut db = conn()?;
    let now = now_iso();
    let tx = db.transaction().map_err(|e| e.to_string())?;
    let mut saved = Vec::new();
    if replace {
        let mut prepared = Vec::new();
        for (index, mut input) in inputs.into_iter().enumerate() {
            input.sort_order = Some(index as i64);
            let seed = empty_model_seed(index as i64, &now);
            prepared.push(normalize_model(merge_input(seed, input), true, true)?);
        }
        tx.execute("DELETE FROM models", [])
            .map_err(|e| e.to_string())?;
        for model in prepared {
            saved.push(insert_new_model(&tx, model)?);
        }
    } else {
        let mut existing: Vec<ModelConfig> = {
            let mut stmt = tx
                .prepare(&format!("{} ORDER BY sort_order, created_at", MODEL_SELECT))
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], row_to_model)
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };
        let mut next_sort = existing
            .iter()
            .map(|m| m.sort_order)
            .max()
            .map(|v| v + 1)
            .unwrap_or(0);
        for input in inputs {
            let provider = input.provider.clone().unwrap_or_default();
            let format_raw = input
                .api_format
                .clone()
                .filter(|f| !f.trim().is_empty())
                .unwrap_or_else(|| default_format(&provider).to_string());
            let format = normalize_api_format(&format_raw)?;
            let base = normalize_base_url(input.base_url.as_deref().unwrap_or(""))?;
            let model_id = input.model_id.as_deref().unwrap_or("").trim().to_string();
            if let Some(pos) = existing.iter().position(|m| {
                m.model_id == model_id && m.base_url == base && m.api_format == format
            }) {
                let mut next = normalize_model(merge_input(existing[pos].clone(), input), true, true)?;
                next.updated_at = now.clone();
                update_model_row(&tx, &next)?;
                existing[pos] = next.clone();
                saved.push(next);
            } else {
                let mut input = input;
                input.sort_order = None;
                let seed = empty_model_seed(next_sort, &now);
                next_sort += 1;
                let model = normalize_model(merge_input(seed, input), true, true)?;
                let created = insert_new_model(&tx, model)?;
                existing.push(created.clone());
                saved.push(created);
            }
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    if let Err(err) = persist_db(&db) {
        return Err(err);
    }
    drop(db);
    let all = list_models()?;
    let ids: std::collections::HashSet<&str> = saved.iter().map(|m| m.id.as_str()).collect();
    Ok(all
        .into_iter()
        .filter(|m| ids.contains(m.id.as_str()))
        .collect())
}

pub fn delete_model(id: &str) -> Result<bool, String> {
    let db = conn()?;
    let deleted = db
        .execute("DELETE FROM models WHERE id = ?1", [id])
        .map_err(|e| e.to_string())?
        > 0;
    if deleted {
        persist_db(&db)?;
    }
    Ok(deleted)
}

pub fn reorder_models(ids: &[String]) -> Result<(), String> {
    let mut db = conn()?;
    let tx = db.transaction().map_err(|e| e.to_string())?;
    let mut next: i64 = tx
        .query_row("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM models", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    for id in ids {
        let changed = tx
            .execute(
                "UPDATE models SET sort_order = ?1 WHERE id = ?2",
                params![next, id],
            )
            .map_err(|e| e.to_string())?;
        if changed > 0 {
            next += 1;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    persist_db(&db)
}

pub fn count_calls() -> Result<i64, String> {
    let db = conn()?;
    db.query_row("SELECT COUNT(*) FROM calls", [], |row| row.get(0))
        .map_err(|e| e.to_string())
}

/// Remove all recorded model calls (the console's call history cache) and
/// reclaim the freed SQLite pages so the database shrinks on disk immediately.
pub fn clear_calls() -> Result<u64, String> {
    let db = conn()?;
    let deleted = db
        .execute("DELETE FROM calls", [])
        .map_err(|e| e.to_string())? as u64;
    db.execute_batch("VACUUM").map_err(|e| e.to_string())?;
    persist_db(&db)?;
    Ok(deleted)
}

pub fn record_call(call: &NewCall) -> Result<(), String> {
    let db = conn()?;
    db.execute(
        "INSERT INTO calls (model_id, model_name, status, stream, ttft_ms, duration_ms, prompt_tokens, completion_tokens, error, request_data, response_data, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
        params![
            call.model_id,
            call.model_name,
            call.status,
            call.stream as i64,
            call.ttft_ms,
            call.duration_ms,
            call.prompt_tokens,
            call.completion_tokens,
            call.error,
            call.request_data,
            call.response_data,
            now_iso(),
        ],
    )
    .map_err(|e| e.to_string())?;
    persist_db(&db)?;
    Ok(())
}

const CALL_COLUMNS: &str = "id, model_id, model_name, status, stream, ttft_ms, duration_ms, prompt_tokens, completion_tokens, error, created_at, CASE WHEN request_data IS NOT NULL OR response_data IS NOT NULL THEN 1 ELSE 0 END";
const CALL_SELECT: &str = "SELECT id, model_id, model_name, status, stream, ttft_ms, duration_ms, prompt_tokens, completion_tokens, error, created_at, CASE WHEN request_data IS NOT NULL OR response_data IS NOT NULL THEN 1 ELSE 0 END FROM calls";

fn row_to_call(row: &rusqlite::Row<'_>) -> rusqlite::Result<CallRecord> {
    Ok(CallRecord {
        id: row.get(0)?,
        model_id: row.get(1)?,
        model_name: row.get(2)?,
        status: row.get(3)?,
        stream: row.get::<_, i64>(4)? != 0,
        ttft_ms: row.get(5)?,
        duration_ms: row.get(6)?,
        prompt_tokens: row.get(7)?,
        completion_tokens: row.get(8)?,
        error: row.get(9)?,
        created_at: row.get(10)?,
        has_detail: row.get::<_, i64>(11)? != 0,
    })
}

pub fn list_calls(limit: usize) -> Result<Vec<CallRecord>, String> {
    let db = conn()?;
    let limit = limit.clamp(1, 500);
    let mut stmt = db
        .prepare(&format!("{CALL_SELECT} ORDER BY id DESC LIMIT ?1"))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([limit as i64], row_to_call)
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

fn parse_detail_value(raw: Option<String>) -> Option<Value> {
    raw.and_then(|text| serde_json::from_str::<Value>(&text).ok().or(Some(Value::String(text))))
}

pub fn get_call_detail(id: i64) -> Result<Option<CallDetail>, String> {
    let db = conn()?;
    let row = db
        .query_row(
            &format!("SELECT {CALL_COLUMNS}, request_data, response_data FROM calls WHERE id = ?1"),
            [id],
            |row| {
                let call = row_to_call(row)?;
                let request_raw: Option<String> = row.get(12)?;
                let response_raw: Option<String> = row.get(13)?;
                Ok((call, request_raw, response_raw))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(row.map(|(call, request_raw, response_raw)| CallDetail {
        call,
        request_data: parse_detail_value(request_raw),
        response_data: parse_detail_value(response_raw),
    }))
}

pub fn get_integration(key: &str) -> Result<Option<String>, String> {
    let db = conn()?;
    db.query_row("SELECT value FROM integration WHERE key = ?1", [key], |r| {
        r.get::<_, Option<String>>(0)
    })
    .optional()
    .map(|v| v.flatten())
    .map_err(|e| e.to_string())
}

pub fn has_integration(key: &str) -> Result<bool, String> {
    let db = conn()?;
    db.query_row("SELECT 1 FROM integration WHERE key = ?1", [key], |_| Ok(()))
        .optional()
        .map(|v| v.is_some())
        .map_err(|e| e.to_string())
}

pub fn set_integration(key: &str, value: Option<&str>) -> Result<(), String> {
    let db = conn()?;
    db.execute(
        "INSERT INTO integration (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )
    .map_err(|e| e.to_string())?;
    persist_db(&db)
}

pub fn remove_integration(key: &str) -> Result<(), String> {
    let db = conn()?;
    db.execute("DELETE FROM integration WHERE key = ?1", params![key])
        .map_err(|e| e.to_string())?;
    persist_db(&db)
}

pub fn get_setting(key: &str) -> Result<Option<String>, String> {
    let db = conn()?;
    db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
        r.get::<_, String>(0)
    })
    .optional()
    .map_err(|e| e.to_string())
}

pub fn set_setting(key: &str, value: &str) -> Result<(), String> {
    let db = conn()?;
    db.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )
    .map_err(|e| e.to_string())?;
    persist_db(&db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_use_one_million_context_and_128k_output() {
        let seeded = empty_model_seed(0, "2026-01-01T00:00:00Z");
        assert_eq!(seeded.context_window, 1048576);
        assert_eq!(seeded.max_output_tokens, 131072);
        let temp = ModelInput {
            base_url: Some("http://127.0.0.1:11434".into()),
            model_id: Some("test-model".into()),
            ..Default::default()
        }
        .into_temp_model(false)
        .unwrap();
        assert_eq!(temp.context_window, 1048576);
        assert_eq!(temp.max_output_tokens, 131072);
    }

    #[test]
    fn migrates_legacy_models_table_in_place() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            r#"
            CREATE TABLE models (
              id TEXT PRIMARY KEY,
              name TEXT NOT NULL UNIQUE,
              enum_id INTEGER NOT NULL UNIQUE,
              display_name TEXT NOT NULL,
              provider TEXT NOT NULL,
              api_format TEXT NOT NULL,
              base_url TEXT NOT NULL,
              api_key TEXT NOT NULL DEFAULT '',
              model_id TEXT NOT NULL,
              context_window INTEGER NOT NULL DEFAULT 131072,
              max_output_tokens INTEGER NOT NULL DEFAULT 8192,
              supports_images INTEGER NOT NULL DEFAULT 0,
              supports_tools INTEGER NOT NULL DEFAULT 1,
              supports_thinking INTEGER NOT NULL DEFAULT 0,
              reasoning_effort TEXT NOT NULL DEFAULT '',
              custom_headers TEXT NOT NULL DEFAULT '{}',
              extra_body TEXT NOT NULL DEFAULT '{}',
              enabled INTEGER NOT NULL DEFAULT 1,
              sort_order INTEGER NOT NULL DEFAULT 0,
              created_at TEXT NOT NULL,
              updated_at TEXT NOT NULL
            );
            INSERT INTO models (id, name, enum_id, display_name, provider, api_format, base_url, api_key, model_id, created_at, updated_at)
            VALUES ('legacy-1', 'legacy', 1000, 'Legacy', 'openai', 'chat', 'https://api.example.com', 'sk-old', 'gpt-x', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
            "#,
        )
        .unwrap();
        migrate_models(&db).unwrap();
        // Running the migration again must be a no-op.
        migrate_models(&db).unwrap();
        let model = db.query_row(MODEL_SELECT, [], row_to_model).unwrap();
        assert_eq!(model.id, "legacy-1");
        assert_eq!(model.api_key, "sk-old");
        assert_eq!(model.base_url, "https://api.example.com");
        assert!(!model.supports_thinking);
        assert!(!model.use_full_url);
        assert!(model.custom_headers_enabled);
        assert!(model.extra_body_enabled);
        assert_eq!(model.thinking_effort, "");
        assert_eq!(model.thinking_budget_tokens, 0);
        assert_eq!(model.tooltip, "");
        assert_eq!(model.group_name, "");
    }
}
