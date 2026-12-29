use crate::gateway::autostart;
use crate::gateway::backup;
use crate::gateway::cloudcode::handle_cloudcode;
use crate::gateway::config::{cert_dir, data_dir, db_path, frontend_dir, local_url};
use crate::gateway::hosts::{
    apply_host, host_status, launch_host, restart_host, restore_host, terminate_host,
};
use crate::gateway::mitm::connect_handler;
use crate::gateway::model_config::{presets, request_url};
use crate::gateway::settings::{
    load_desktop_settings, update_desktop_settings, DesktopSettingsPatch,
};
use crate::gateway::store::{
    clear_calls, count_calls, delete_model, duplicate_model, get_call_detail, get_model, list_calls,
    list_models, mask_key, reorder_models, save_model, ModelConfig, ModelInput,
};
use crate::gateway::upstream::{discover_models, test_model, UpstreamError};
use axum::body::{to_bytes, Body};
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::middleware::Next;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub port: u16,
}

pub type SharedState = Arc<AppState>;

fn ok(data: Value) -> Response<Body> {
    (StatusCode::OK, Json(data)).into_response()
}

fn created(data: Value) -> Response<Body> {
    (StatusCode::CREATED, Json(data)).into_response()
}

fn err(status: StatusCode, message: impl AsRef<str>) -> Response<Body> {
    (status, Json(json!({"error": message.as_ref()}))).into_response()
}

/// Never expose raw API keys through the REST API. The stored key stays on the
/// backend; list/detail responses get a masked preview and a `hasApiKey` flag,
/// and blank key fields on update keep the existing secret.
fn public_model(model: &ModelConfig) -> Value {
    let mut value = serde_json::to_value(model).unwrap_or_else(|_| json!({}));
    let has_key = !model.api_key.trim().is_empty();
    value["apiKey"] = json!(mask_key(&model.api_key));
    value["hasApiKey"] = json!(has_key);
    if let Ok(url) = request_url(model, true) {
        value["requestUrl"] = json!(url);
    }
    value
}

fn public_models(models: &[ModelConfig]) -> Vec<Value> {
    models.iter().map(public_model).collect()
}

fn upstream_error(e: &UpstreamError) -> Response<Body> {
    (
        StatusCode::BAD_GATEWAY,
        Json(json!({
            "error": e.to_string(),
            "upstreamStatus": e.status,
            "upstreamBody": e.body,
        })),
    )
        .into_response()
}

async fn read_json_body(req: Request<Body>, limit: usize) -> Result<Value, Response<Body>> {
    let bytes = to_bytes(req.into_body(), limit)
        .await
        .map_err(|_| err(StatusCode::PAYLOAD_TOO_LARGE, "请求体过大"))?;
    if bytes.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(&bytes)
        .map_err(|e| err(StatusCode::BAD_REQUEST, format!("请求 JSON 无效：{}", e)))
}

async fn check_loopback(req: Request<Body>, next: Next) -> Response<Body> {
    // CONNECT 请求来自本地 HTTPS 代理（客户端把目标主机放进 Host 头），
    // 监听地址本身已限制在 127.0.0.1，因此不对其做 Host 校验，否则所有
    // 经代理的请求都会在进入代理处理器前被 403 拒绝。
    if req.method() == Method::CONNECT {
        return next.run(req).await;
    }
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_lowercase();
    if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]") {
        return err(StatusCode::FORBIDDEN, "仅允许本机访问");
    }
    next.run(req).await
}

fn database_size_bytes() -> u64 {
    let db = db_path();
    let mut total = 0u64;
    for path in [db.clone(), std::path::PathBuf::from(format!("{}-wal", db.display()))] {
        if let Ok(meta) = std::fs::metadata(path) {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

async fn status(State(state): State<SharedState>) -> Response<Body> {
    let models = match list_models() {
        Ok(m) => m,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let call_count = match count_calls() {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match host_status(state.port).await {
        Ok(hosts) => ok(json!({
            "gateway": local_url(state.port),
            "hosts": hosts,
            "modelCount": models.len(),
            "enabledModelCount": models.iter().filter(|m| m.enabled).count(),
            "callCount": call_count,
            "dataDir": data_dir().to_string_lossy(),
            "dbPath": db_path().to_string_lossy(),
            "dbSizeBytes": database_size_bytes(),
            "dbEncrypted": true,
            "certDir": cert_dir().to_string_lossy(),
            "version": env!("CARGO_PKG_VERSION"),
            "platform": std::env::consts::OS,
            "presets": presets(),
            "desktop": load_desktop_settings(),
            "autoStart": autostart::status(),
        })),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_desktop_settings() -> Response<Body> {
    ok(json!(load_desktop_settings()))
}

async fn update_desktop_settings_route(req: Request<Body>) -> Response<Body> {
    let body = match read_json_body(req, 16 * 1024).await {
        Ok(body) => body,
        Err(resp) => return resp,
    };
    let patch: DesktopSettingsPatch = match serde_json::from_value(body) {
        Ok(patch) => patch,
        Err(e) => return err(StatusCode::BAD_REQUEST, format!("设置参数无效：{e}")),
    };
    match update_desktop_settings(patch) {
        Ok(saved) => ok(json!(saved)),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_autostart_settings() -> Response<Body> {
    ok(json!(autostart::status()))
}

async fn update_autostart_settings(req: Request<Body>) -> Response<Body> {
    let body = match read_json_body(req, 16 * 1024).await {
        Ok(body) => body,
        Err(resp) => return resp,
    };
    let Some(enabled) = body.get("enabled").and_then(|v| v.as_bool()) else {
        return err(StatusCode::BAD_REQUEST, "缺少 enabled 参数");
    };
    match autostart::set_enabled(enabled) {
        Ok(status) => ok(json!(status)),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn export_config_route() -> Response<Body> {
    let data = match backup::export_config() {
        Ok(data) => data,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let body = serde_json::to_string_pretty(&data).unwrap_or_else(|_| "{}".to_string());
    let filename = format!(
        "antigravity-byok-config-{}.json",
        Utc::now().format("%Y%m%d-%H%M%S")
    );
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(body))
        .unwrap()
}

async fn import_config_route(req: Request<Body>) -> Response<Body> {
    let body = match read_json_body(req, 16 * 1024 * 1024).await {
        Ok(body) => body,
        Err(resp) => return resp,
    };
    let config = body.get("config").cloned().unwrap_or_else(|| body.clone());
    let mode = body
        .get("mode")
        .and_then(|v| v.as_str())
        .unwrap_or("merge");
    match backup::import_config(&config, mode) {
        Ok(result) => {
            let models = list_models().unwrap_or_default();
            ok(json!({
                "result": result,
                "models": public_models(&models),
                "desktop": load_desktop_settings(),
            }))
        }
        Err(e) => err(StatusCode::BAD_REQUEST, e),
    }
}

async fn host_action(
    State(state): State<SharedState>,
    Path((host, action)): Path<(String, String)>,
) -> Response<Body> {
    if !matches!(host.as_str(), "ide" | "app" | "cli") {
        return err(StatusCode::NOT_FOUND, format!("未知主机：{}", host));
    }
    let result = match action.as_str() {
        "apply" => apply_host(&host, state.port).await,
        "restore" => restore_host(&host, state.port).await,
        "launch" => launch_host(&host, state.port).await,
        "terminate" => terminate_host(&host).await,
        "restart" => restart_host(&host, state.port).await,
        _ => return err(StatusCode::NOT_FOUND, format!("未知操作：{}", action)),
    };
    match result {
        Ok(v) => ok(v),
        Err(e) => err(StatusCode::BAD_REQUEST, e),
    }
}

async fn get_models() -> Response<Body> {
    match list_models() {
        Ok(models) => ok(json!({"models": public_models(&models), "presets": presets()})),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_model(req: Request<Body>) -> Response<Body> {
    let input: ModelInput = match read_json_body(req, 1024 * 1024).await {
        Ok(v) => match serde_json::from_value(v) {
            Ok(i) => i,
            Err(e) => return err(StatusCode::BAD_REQUEST, e.to_string()),
        },
        Err(resp) => return resp,
    };
    if input.base_url.as_deref().unwrap_or("").trim().is_empty()
        || input.model_id.as_deref().unwrap_or("").trim().is_empty()
    {
        return err(StatusCode::BAD_REQUEST, "请填写服务地址和模型名称");
    }
    match save_model(input, None) {
        Ok(model) => created(json!({"model": public_model(&model)})),
        Err(e) => err(StatusCode::BAD_REQUEST, e),
    }
}

async fn reorder(req: Request<Body>) -> Response<Body> {
    let value = match read_json_body(req, 1024 * 1024).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let ids: Vec<String> = value
        .get("ids")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    match reorder_models(&ids).and_then(|_| list_models()) {
        Ok(models) => ok(json!({"models": public_models(&models), "presets": presets()})),
        Err(e) => err(StatusCode::BAD_REQUEST, e),
    }
}

async fn test_url(req: Request<Body>) -> Response<Body> {
    let input: ModelInput = match read_json_body(req, 1024 * 1024).await {
        Ok(v) => match serde_json::from_value(v) {
            Ok(i) => i,
            Err(e) => return err(StatusCode::BAD_REQUEST, e.to_string()),
        },
        Err(resp) => return resp,
    };
    let model = match input.into_temp_model(true) {
        Ok(model) => model,
        Err(e) => return err(StatusCode::BAD_REQUEST, e),
    };
    match test_model(&model).await {
        Ok(result) => ok(json!({"result": result})),
        Err(e) => upstream_error(&e),
    }
}

async fn discover_url(req: Request<Body>) -> Response<Body> {
    let input: ModelInput = match read_json_body(req, 1024 * 1024).await {
        Ok(v) => match serde_json::from_value(v) {
            Ok(i) => i,
            Err(e) => return err(StatusCode::BAD_REQUEST, e.to_string()),
        },
        Err(resp) => return resp,
    };
    let model = match input.into_temp_model(false) {
        Ok(model) => model,
        Err(e) => return err(StatusCode::BAD_REQUEST, e),
    };
    match discover_models(&model).await {
        Ok(models) => ok(json!({"models": models})),
        Err(e) => upstream_error(&e),
    }
}

async fn get_model_route(Path(id): Path<String>) -> Response<Body> {
    match get_model(&id) {
        Ok(Some(m)) => ok(json!({"model": public_model(&m)})),
        Ok(None) => err(StatusCode::NOT_FOUND, "模型不存在"),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn model_action(Path(id): Path<String>, req: Request<Body>) -> Response<Body> {
    let method = req.method().clone();
    let model = match get_model(&id) {
        Ok(Some(m)) => m,
        Ok(None) => return err(StatusCode::NOT_FOUND, "模型不存在"),
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match method {
        Method::PUT => {
            let input: ModelInput = match read_json_body(req, 1024 * 1024).await {
                Ok(v) => match serde_json::from_value(v) {
                    Ok(i) => i,
                    Err(e) => return err(StatusCode::BAD_REQUEST, e.to_string()),
                },
                Err(resp) => return resp,
            };
            match save_model(input, Some(&model.id)) {
                Ok(updated) => ok(json!({"model": public_model(&updated)})),
                Err(e) => err(StatusCode::BAD_REQUEST, e),
            }
        }
        Method::DELETE => match delete_model(&model.id) {
            Ok(_) => ok(json!({"deleted": true})),
            Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
        },
        _ => err(StatusCode::METHOD_NOT_ALLOWED, "不支持的操作"),
    }
}

async fn model_sub_action(
    Path((id, action)): Path<(String, String)>,
) -> Response<Body> {
    let model = match get_model(&id) {
        Ok(Some(m)) => m,
        Ok(None) => return err(StatusCode::NOT_FOUND, "模型不存在"),
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match action.as_str() {
        "test" => match test_model(&model).await {
            Ok(result) => ok(json!({"result": result})),
            Err(e) => upstream_error(&e),
        },
        "discover" => match discover_models(&model).await {
            Ok(models) => ok(json!({"models": models})),
            Err(e) => upstream_error(&e),
        },
        "duplicate" => match duplicate_model(&model.id) {
            Ok(copy) => created(json!({"model": public_model(&copy)})),
            Err(e) => err(StatusCode::BAD_REQUEST, e),
        },
        _ => err(StatusCode::NOT_FOUND, format!("未知接口：{}", action)),
    }
}

async fn get_calls() -> Response<Body> {
    match list_calls(100) {
        Ok(calls) => ok(json!({"calls": calls})),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_call_route(Path(id): Path<i64>) -> Response<Body> {
    match get_call_detail(id) {
        Ok(Some(call)) => ok(json!({ "call": call })),
        Ok(None) => err(StatusCode::NOT_FOUND, "调用记录不存在"),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn clear_cache() -> Response<Body> {
    match clear_calls() {
        Ok(cleared) => ok(json!({
            "clearedCalls": cleared,
            "callCount": count_calls().unwrap_or(0),
            "dbSizeBytes": database_size_bytes(),
        })),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn mime_for(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "json" => "application/json; charset=utf-8",
        "png" => "image/png",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

/// Frontend assets embedded at compile time so the gateway also serves the
/// console when the app is installed on another machine (where the repo
/// checkout does not exist).
const EMBEDDED_ASSETS: &[(&str, &str, &str)] = &[
    ("/", include_str!("../../../src/index.html"), "text/html; charset=utf-8"),
    ("/index.html", include_str!("../../../src/index.html"), "text/html; charset=utf-8"),
    ("/assets/style.css", include_str!("../../../src/style.css"), "text/css; charset=utf-8"),
    ("/assets/app.js", include_str!("../../../src/app.js"), "text/javascript; charset=utf-8"),
];

fn embedded_asset(pathname: &str) -> Option<Response<Body>> {
    let (_, body, mime) = EMBEDDED_ASSETS.iter().find(|(path, _, _)| *path == pathname)?;
    Some(
        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, HeaderValue::from_static(mime))
            .header(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"))
            .body(Body::from(*body))
            .unwrap(),
    )
}

fn disk_asset(pathname: &str) -> Option<Response<Body>> {
    let rel = if pathname == "/" {
        "index.html".to_string()
    } else {
        pathname.trim_start_matches('/').to_string()
    };
    let rel = rel.strip_prefix("assets/").unwrap_or(&rel).to_string();
    let root = frontend_dir();
    let file = root.join(&rel);
    // Prevent path traversal outside the web root.
    if !file.starts_with(&root) || !file.is_file() {
        return None;
    }
    let bytes = std::fs::read(&file).ok()?;
    let mime = mime_for(&file.to_string_lossy());
    Some(
        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, HeaderValue::from_static(mime))
            .header(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"))
            .body(Body::from(bytes))
            .unwrap(),
    )
}

async fn serve_static(pathname: String) -> Response<Body> {
    // Debug builds prefer live files from src/ (edit UI without recompiling the
    // gateway); release builds serve the embedded assets first so the installed
    // app never depends on the source checkout.
    let (primary, fallback) = if cfg!(debug_assertions) {
        (disk_asset(&pathname), embedded_asset(&pathname))
    } else {
        (embedded_asset(&pathname), disk_asset(&pathname))
    };
    primary
        .or(fallback)
        .unwrap_or_else(|| (StatusCode::NOT_FOUND, "Not found").into_response())
}

async fn fallback(req: Request<Body>) -> Response<Body> {
    if req.method() == Method::CONNECT {
        return connect_handler(req).await;
    }
    if req.uri().path().starts_with("/v1internal") {
        return handle_cloudcode(req).await;
    }
    serve_static(req.uri().path().to_string()).await
}

pub fn router(port: u16) -> Router {
    let state = Arc::new(AppState { port });
    Router::new()
        .route("/api/status", get(status))
        .route(
            "/api/desktop/settings",
            get(get_desktop_settings).put(update_desktop_settings_route),
        )
        .route(
            "/api/desktop/autostart",
            get(get_autostart_settings).put(update_autostart_settings),
        )
        .route("/api/config/export", get(export_config_route))
        .route("/api/config/import", post(import_config_route))
        .route("/api/hosts/{host}/{action}", post(host_action))
        .route("/api/models", get(get_models).post(create_model))
        .route("/api/models/reorder", post(reorder))
        .route("/api/models/test-url", post(test_url))
        .route("/api/models/discover-url", post(discover_url))
        .route("/api/models/{id}", get(get_model_route).put(model_action).delete(model_action))
        .route("/api/models/{id}/{action}", post(model_sub_action))
        .route("/api/calls", get(get_calls))
        .route("/api/calls/{id}", get(get_call_route))
        .route("/api/cache/clear", post(clear_cache))
        .fallback(fallback)
        .layer(axum::middleware::from_fn(check_loopback))
        .with_state(state)
}
