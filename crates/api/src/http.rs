use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, FromRequest, Multipart, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::watch;
use crate::agents::{self, DaemonAuth};
use crate::auth::{self, AuthUser};
use crate::catalog::{self, Catalog, EntryBody};
use crate::catalog_assets::{self, McpConfig, McpImport, SkillFiles, SkillImport};
use crate::db::Db;
use crate::error::json_error;
use crate::store::{self, MoveTask, PatchTask};
use crate::time::{calendar_day_in_shanghai, today_in_shanghai};

#[derive(Clone)]
pub struct AppState {
    db: Arc<Mutex<Db>>,
    web_dist: Option<PathBuf>,
    chat_changed: watch::Sender<()>,
    squad_changed: watch::Sender<()>,
}

#[derive(Clone)]
struct CurrentUser(AuthUser);

pub fn router(db: Db, web_dist: Option<PathBuf>) -> Router {
    let state = AppState {
        db: Arc::new(Mutex::new(db)),
        web_dist,
        chat_changed: watch::channel(()).0,
        squad_changed: watch::channel(()).0,
    };
    let public = Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/auth/login", post(login))
        .route("/api/v1/daemon/login", post(daemon_machine_login))
        .route("/api/v1/openapi.json", get(openapi_json))
        .route("/api/docs", get(docs))
        .route("/files/task-attachments/{attachment_id}", get(get_public_task_attachment));
    let protected = Router::new()
        .route("/api/v1/auth/logout", post(logout))
        .route("/api/v1/auth/refresh", post(refresh))
        .route("/api/v1/auth/me", get(me))
        .route("/api/v1/workspace", get(workspace))
        .route("/api/v1/projects", get(list_projects).post(create_project))
        .route("/api/v1/projects/{project_id}", patch(patch_project).delete(delete_project))
        .route("/api/v1/work-item-context", get(work_item_projects))
        .route("/api/v1/projects/{project_id}/work-item-context", get(work_item_context))
        .route("/api/v1/projects/{project_id}/board", get(board))
        .route("/api/v1/projects/{project_id}/chat", get(get_project_chat))
        .route(
            "/api/v1/projects/{project_id}/chat/messages",
            post(send_project_chat).layer(DefaultBodyLimit::max(42 * 1024 * 1024)),
        )
        .route("/api/v1/projects/{project_id}/themes", post(create_theme))
        .route(
            "/api/v1/themes/{theme_id}",
            patch(patch_theme).delete(delete_theme),
        )
        .route("/api/v1/projects/{project_id}/tasks", post(create_task))
        .route("/api/v1/projects/{project_id}/calendar", get(calendar))
        .route("/api/v1/tasks", get(list_tasks))
        .route(
            "/api/v1/tasks/{task_id}",
            get(get_task).patch(patch_task).delete(delete_task),
        )
        .route("/api/v1/tasks/{task_id}/move", post(move_task))
        .route("/api/v1/tasks/{task_id}/execute", post(execute_task))
        .route("/api/v1/tasks/{task_id}/activities", get(activities))
        .route(
            "/api/v1/tasks/{task_id}/comments",
            get(list_comments).post(create_comment),
        )
        .route(
            "/api/v1/tasks/{task_id}/comments/{comment_id}",
            patch(patch_comment).delete(delete_comment),
        )
        .route(
            "/api/v1/tasks/{task_id}/comments/{comment_id}/reactions/{emoji}",
            put(add_reaction).delete(remove_reaction),
        )
        .route(
            "/api/v1/tasks/{task_id}/progress",
            get(list_progress).post(create_progress),
        )
        .route(
            "/api/v1/tasks/{task_id}/progress/{entry_id}",
            delete(delete_progress),
        )
        .route(
            "/api/v1/tasks/{task_id}/attachments",
            get(list_task_attachments)
                .post(upload_task_attachments)
                .layer(DefaultBodyLimit::max(42 * 1024 * 1024)),
        )
        .route(
            "/api/v1/tasks/{task_id}/attachments/{attachment_id}",
            get(get_task_attachment).delete(delete_task_attachment),
        )
        .route("/api/v1/labels", get(list_labels).post(create_label))
        .route(
            "/api/v1/labels/{label_id}",
            patch(patch_label).delete(delete_label),
        )
        .route("/api/v1/journal", get(journal).post(create_journal))
        .route("/api/v1/journal/entries/{entry_id}", delete(delete_journal))
        .route("/api/v1/auth/daemon-token", post(issue_daemon_token))
        .route("/api/v1/auth/daemon-tokens", get(list_daemon_tokens))
        .route(
            "/api/v1/auth/daemon-tokens/{token_id}",
            delete(revoke_daemon_token),
        )
        .route("/api/v1/agents", get(list_agents).post(create_agent))
        .route("/api/v1/agents/{agent_id}", patch(patch_agent))
        .route("/api/v1/squads", get(list_squads).post(create_squad))
        .route("/api/v1/squads/{squad_id}", get(get_squad).patch(patch_squad))
        .route("/api/v1/squads/{squad_id}/members", post(add_squad_member))
        .route(
            "/api/v1/squads/{squad_id}/members/{agent_id}",
            delete(remove_squad_member),
        )
        .route("/api/v1/squads/{squad_id}/runs", post(launch_squad))
        .route("/api/v1/squads/{squad_id}/chat", get(get_squad_chat))
        .route("/api/v1/squads/{squad_id}/chat/stream", get(stream_squad_chat))
        .route(
            "/api/v1/squads/{squad_id}/chat/messages",
            post(send_squad_chat).layer(DefaultBodyLimit::max(42 * 1024 * 1024)),
        )
        .route("/api/v1/squads/{squad_id}/pause", post(pause_squad))
        .route("/api/v1/squads/{squad_id}/resume", post(resume_squad))
        .route("/api/v1/squad-runs/{run_id}", get(get_squad_run))
        .route("/api/v1/squad-runs/{run_id}/tasks", post(add_squad_task))
        .route("/api/v1/squad-runs/{run_id}/stop", post(stop_squad_run))
        .route(
            "/api/v1/agents/{agent_id}/mounts",
            get(get_agent_mounts).put(put_agent_mounts),
        )
        .route(
            "/api/v1/squad-layer/mounts",
            get(get_squad_layer_mounts).put(put_squad_layer_mounts),
        )
        .merge(catalog_routes("/api/v1/skills", Catalog::Skills))
        .merge(catalog_routes("/api/v1/mcp-servers", Catalog::McpServers))
        .route(
            "/api/v1/skills/import",
            post(import_skill).layer(DefaultBodyLimit::max(52 * 1024 * 1024)),
        )
        .route("/api/v1/mcp-servers/import", post(import_mcp))
        .route(
            "/api/v1/skills/{id}/files",
            get(get_skill_files).put(put_skill_files).layer(DefaultBodyLimit::max(52 * 1024 * 1024)),
        )
        .route(
            "/api/v1/mcp-servers/{id}/configuration",
            get(get_mcp_configuration).put(put_mcp_configuration),
        )
        .route("/api/v1/runtimes", get(list_runtimes))
        .route("/api/v1/chat", get(get_chat))
        .route("/api/v1/chat/stream", get(stream_chat))
        .route("/api/v1/chat/agent", post(ensure_chat_agent))
        .route(
            "/api/v1/chat/messages",
            post(send_chat_message).layer(DefaultBodyLimit::max(42 * 1024 * 1024)),
        )
        .route("/api/v1/chat/attachments/{id}", get(get_chat_attachment))
        .route("/api/v1/voice/status", get(voice_status))
        .route(
            "/api/v1/voice/recognize",
            post(voice_recognize).layer(DefaultBodyLimit::max(4 * 1024 * 1024)),
        )
        .route("/api/v1/voice/corrections", post(voice_corrections))
        .route("/api/v1/voice/pending", get(voice_pending))
        .route("/api/v1/voice/hotwords", get(voice_hotwords))
        .route("/api/v1/voice/hotwords/commit", post(voice_commit_hotwords))
        .route("/api/v1/drafts", get(list_drafts).post(create_draft))
        .route("/api/v1/drafts/{draft_id}", get(get_draft).patch(patch_draft).delete(discard_draft))
        .route("/api/v1/drafts/{draft_id}/items", post(create_draft_item))
        .route(
            "/api/v1/drafts/{draft_id}/items/{item_id}",
            patch(patch_draft_item).delete(delete_draft_item),
        )
        .route("/api/v1/drafts/{draft_id}/items/{item_id}/labels", put(put_draft_labels))
        .route(
            "/api/v1/drafts/{draft_id}/messages",
            post(send_draft_message).layer(DefaultBodyLimit::max(42 * 1024 * 1024)),
        )
        .route("/api/v1/drafts/{draft_id}/promote", post(promote_draft))
        .layer(middleware::from_fn_with_state(state.clone(), require_auth));
    let daemon = Router::new()
        .route("/api/v1/daemon/register", post(daemon_register))
        .route("/api/v1/daemon/recover", post(daemon_recover))
        .route("/api/v1/daemon/heartbeat", post(daemon_heartbeat))
        .route("/api/v1/daemon/tasks/claim", post(daemon_claim))
        .route("/api/v1/daemon/tasks/{task_id}/finish", post(daemon_finish))
        .route("/api/v1/daemon/chat/events", post(daemon_chat_events))
        .route("/api/v1/daemon/chat-attachments/{id}", get(get_chat_attachment))
        .route(
            "/api/v1/daemon/runs/{run_id}/skills/{skill_id}/files",
            get(daemon_skill_files),
        )
        .route(
            "/api/v1/daemon/runs/{run_id}/mcp-servers/{server_id}/configuration",
            get(daemon_mcp_configuration),
        )
        .route(
            "/api/v1/daemon/agents/{agent_id}/acp",
            get(daemon_acp_state).post(daemon_record_acp),
        )
        .layer(middleware::from_fn_with_state(state.clone(), require_daemon));
    public
        .merge(protected)
        .merge(daemon)
        .fallback(fallback)
        .with_state(state)
}

async fn require_auth(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let header = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let user = {
        let db = state.db.lock().expect("db");
        match auth::resolve_access(
            &db.conn,
            auth::bearer_from_header(header.as_deref()).as_deref(),
        ) {
            Ok(user) => user,
            Err(err) => return err.into_response(),
        }
    };
    let Some(user) = user else {
        return json_error(StatusCode::UNAUTHORIZED, "unauthorized", "请先登录");
    };
    req.extensions_mut().insert(CurrentUser(user));
    next.run(req).await
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "message": "服务正常",
        "product": "个人工作台"
    }))
}

async fn voice_status() -> impl IntoResponse {
    Json(crate::voice::status())
}

async fn voice_recognize(body: axum::body::Bytes) -> Response {
    match crate::voice::recognize_pcm(&body).await {
        Ok(text) => Json(json!({ "text": text })).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VoiceCorrectionBody {
    asr_text: String,
    final_text: String,
    surface: String,
}

async fn voice_corrections(
    State(state): State<AppState>,
    body: Result<Json<VoiceCorrectionBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let known = {
        let db = state.db.lock().expect("db");
        match crate::voice::pending_word_set(&db.conn) {
            Ok(words) => words,
            Err(err) => return err.into_response(),
        }
    };
    let added = match crate::voice::record_corrections(
        known,
        &body.asr_text,
        &body.final_text,
        &body.surface,
    )
    .await
    {
        Ok(words) => words,
        Err(err) => return err.into_response(),
    };
    let db = state.db.lock().expect("db");
    match crate::voice::insert_pending(
        &db.conn,
        &added,
        &body.asr_text,
        &body.final_text,
        &body.surface,
    ) {
        Ok(()) => Json(json!({ "added": added })).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn voice_pending(State(state): State<AppState>) -> Response {
    let db = state.db.lock().expect("db");
    match crate::voice::list_pending(&db.conn) {
        Ok(words) => Json(json!({ "words": words })).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn voice_hotwords() -> Response {
    match crate::voice::cloud_hotwords().await {
        Ok(words) => Json(json!({ "words": words })).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn voice_commit_hotwords(State(state): State<AppState>) -> Response {
    let pending = {
        let db = state.db.lock().expect("db");
        match crate::voice::list_pending(&db.conn) {
            Ok(words) => words.into_iter().map(|item| item.word).collect::<Vec<_>>(),
            Err(err) => return err.into_response(),
        }
    };
    match crate::voice::commit_pending(pending.clone()).await {
        Ok((words, added)) => {
            if !pending.is_empty() {
                let db = state.db.lock().expect("db");
                if let Err(err) = crate::voice::clear_pending_words(&db.conn, &pending) {
                    return err.into_response();
                }
            }
            Json(json!({ "words": words, "added": added })).into_response()
        }
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
struct LoginBody {
    account: String,
    password: String,
}

async fn login(State(state): State<AppState>, body: Result<Json<LoginBody>, axum::extract::rejection::JsonRejection>) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    if body.account.trim().is_empty()
        || body.account.chars().count() > 80
        || body.password.is_empty()
        || body.password.chars().count() > 200
    {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    }
    let db = state.db.lock().expect("db");
    match auth::login(&db.conn, &body.account, &body.password) {
        Ok(Some(session)) => Json(json!({
            "token": session.token,
            "expiresAt": session.expires_at,
            "user": { "id": session.user.id, "account": session.user.account }
        }))
        .into_response(),
        Ok(None) => json_error(StatusCode::UNAUTHORIZED, "unauthorized", "账号或密码错误"),
        Err(err) => err.into_response(),
    }
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let token = bearer(&headers);
    let db = state.db.lock().expect("db");
    if let Err(err) = auth::logout(&db.conn, token.as_deref()) {
        return err.into_response();
    }
    StatusCode::NO_CONTENT.into_response()
}

async fn refresh(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let token = bearer(&headers);
    let db = state.db.lock().expect("db");
    match auth::refresh_session(&db.conn, token.as_deref()) {
        Ok(Some(session)) => Json(json!({
            "token": session.token,
            "expiresAt": session.expires_at,
            "user": { "id": session.user.id, "account": session.user.account }
        }))
        .into_response(),
        Ok(None) => json_error(StatusCode::UNAUTHORIZED, "unauthorized", "会话无效或已过期"),
        Err(err) => err.into_response(),
    }
}

async fn me(axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>) -> impl IntoResponse {
    Json(json!({ "id": user.id, "account": user.account }))
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    auth::bearer_from_header(headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()))
}

#[derive(Clone)]
struct CurrentDaemon(DaemonAuth);

async fn require_daemon(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let header_value = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let auth = {
        let db = state.db.lock().expect("db");
        let principal = match auth::resolve_daemon_token(
            &db.conn,
            auth::bearer_from_header(header_value.as_deref()).as_deref(),
        ) {
            Ok(principal) => principal,
            Err(err) => return err.into_response(),
        };
        let Some(principal) = principal else {
            return json_error(StatusCode::UNAUTHORIZED, "unauthorized", "请先登录");
        };
        let workspace_id = match agents::shared_workspace(&db.conn) {
            Ok(id) => id,
            Err(err) => return err.into_response(),
        };
        DaemonAuth {
            token_id: principal.token_id,
            user_id: principal.user_id,
            workspace_id,
        }
    };
    req.extensions_mut().insert(CurrentDaemon(auth));
    next.run(req).await
}

async fn daemon_machine_login(State(state): State<AppState>) -> Response {
    let db = state.db.lock().expect("db");
    let user_id = match auth::ensure_machine_user(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    let (token, id) = match auth::issue_daemon_token(&db.conn, &user_id) {
        Ok(issued) => issued,
        Err(err) => return err.into_response(),
    };
    let created_at: Result<String, _> = db.conn.query_row(
        "SELECT created_at FROM daemon_tokens WHERE id = ?1",
        rusqlite::params![id],
        |row| row.get(0),
    );
    match created_at {
        Ok(created_at) => (
            StatusCode::CREATED,
            Json(json!({ "token": token, "id": id, "createdAt": created_at })),
        )
            .into_response(),
        Err(err) => crate::error::Fail::internal(err.to_string()).into_response(),
    }
}

async fn issue_daemon_token(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
) -> Response {
    let db = state.db.lock().expect("db");
    let (token, id) = match auth::issue_daemon_token(&db.conn, &user.id) {
        Ok(issued) => issued,
        Err(err) => return err.into_response(),
    };
    let created_at: Result<String, _> = db.conn.query_row(
        "SELECT created_at FROM daemon_tokens WHERE id = ?1",
        rusqlite::params![id],
        |row| row.get(0),
    );
    match created_at {
        Ok(created_at) => (
            StatusCode::CREATED,
            Json(json!({ "token": token, "id": id, "createdAt": created_at })),
        )
            .into_response(),
        Err(err) => crate::error::Fail::internal(err.to_string()).into_response(),
    }
}

async fn list_daemon_tokens(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
) -> Response {
    let db = state.db.lock().expect("db");
    match auth::list_daemon_tokens(&db.conn, &user.id) {
        Ok(rows) => Json(json!({
            "tokens": rows.iter().map(|row| json!({
                "id": row.id,
                "createdAt": row.created_at,
            })).collect::<Vec<_>>()
        }))
        .into_response(),
        Err(err) => err.into_response(),
    }
}

async fn revoke_daemon_token(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
    AxumPath(token_id): AxumPath<String>,
) -> Response {
    let db = state.db.lock().expect("db");
    match auth::revoke_daemon_token(&db.conn, &user.id, &token_id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "not_found", "令牌不存在"),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MountsBody {
    #[serde(default)]
    skill_ids: Vec<String>,
    #[serde(default)]
    mcp_server_ids: Vec<String>,
}

async fn get_agent_mounts(State(state): State<AppState>, AxumPath(agent_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = match agents::shared_workspace(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match agents::mounts(&db.conn, &workspace_id, &agent_id) {
        Ok(rows) => Json(rows).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn put_agent_mounts(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
    body: Result<Json<MountsBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    let workspace_id = match agents::shared_workspace(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match agents::replace_mounts(
        &db.conn,
        &workspace_id,
        &agent_id,
        &body.skill_ids,
        &body.mcp_server_ids,
    ) {
        Ok(rows) => Json(rows).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn get_squad_layer_mounts(State(state): State<AppState>) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = match agents::shared_workspace(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match agents::squad_layer_mounts(&db.conn, &workspace_id) {
        Ok(rows) => Json(rows).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn put_squad_layer_mounts(
    State(state): State<AppState>,
    body: Result<Json<MountsBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    let workspace_id = match agents::shared_workspace(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match agents::replace_squad_layer_mounts(
        &db.conn,
        &workspace_id,
        &body.skill_ids,
        &body.mcp_server_ids,
    ) {
        Ok(rows) => Json(rows).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn daemon_skill_files(
    State(state): State<AppState>,
    axum::Extension(CurrentDaemon(auth)): axum::Extension<CurrentDaemon>,
    AxumPath((run_id, skill_id)): AxumPath<(String, String)>,
) -> Response {
    let db = state.db.lock().expect("db");
    match agents::claimed_skill_files(&db.conn, &auth, &run_id, &skill_id) {
        Ok(files) => Json(files).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn daemon_mcp_configuration(
    State(state): State<AppState>,
    axum::Extension(CurrentDaemon(auth)): axum::Extension<CurrentDaemon>,
    AxumPath((run_id, server_id)): AxumPath<(String, String)>,
) -> Response {
    let db = state.db.lock().expect("db");
    match agents::claimed_mcp_config(&db.conn, &auth, &run_id, &server_id) {
        Ok(config) => Json(config).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn list_agents(State(state): State<AppState>) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = match agents::shared_workspace(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match agents::list_agents(&db.conn, &workspace_id) {
        Ok(rows) => Json(json!({ "agents": rows })).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateAgentBody {
    name: String,
    runtime_id: String,
    description: Option<String>,
    instructions: Option<String>,
    pm_schedulable: Option<bool>,
}

async fn create_agent(
    State(state): State<AppState>,
    body: Result<Json<CreateAgentBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    let workspace_id = match agents::shared_workspace(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match agents::create_agent(
        &db.conn,
        &workspace_id,
        &body.name,
        &body.runtime_id,
        body.description.as_deref().or(body.instructions.as_deref()).unwrap_or_default(),
    ) {
        Ok(agent) => {
            if let Some(pm_schedulable) = body.pm_schedulable {
                match agents::patch_agent(
                    &db.conn,
                    &workspace_id,
                    &agent.id,
                    None,
                    None,
                    None,
                    None,
                    Some(pm_schedulable),
                ) {
                    Ok(agent) => (StatusCode::CREATED, Json(agent)).into_response(),
                    Err(err) => err.into_response(),
                }
            } else {
                (StatusCode::CREATED, Json(agent)).into_response()
            }
        }
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PatchAgentBody {
    name: Option<String>,
    instructions: Option<String>,
    runtime_id: Option<String>,
    archived: Option<bool>,
    description: Option<String>,
    pm_schedulable: Option<bool>,
}

async fn patch_agent(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
    body: Result<Json<PatchAgentBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    let workspace_id = match agents::shared_workspace(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match agents::patch_agent(
        &db.conn,
        &workspace_id,
        &agent_id,
        body.name.as_deref(),
        body.runtime_id.as_deref(),
        body.archived,
        body.description.as_deref().or(body.instructions.as_deref()),
        body.pm_schedulable,
    ) {
        Ok(agent) => Json(agent).into_response(),
        Err(err) => err.into_response(),
    }
}

fn shared_workspace_id(conn: &rusqlite::Connection) -> Result<String, crate::Fail> {
    agents::shared_workspace(conn)
}

async fn list_squads(State(state): State<AppState>) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match crate::squad::list_squads(&db.conn, &workspace_id) {
        Ok(rows) => Json(json!({ "squads": rows })).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn get_squad(State(state): State<AppState>, AxumPath(squad_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match crate::squad::get_squad(&db.conn, &workspace_id, &squad_id) {
        Ok(squad) => Json(squad).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SquadMemberBody {
    agent_id: String,
    role: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateSquadBody {
    name: String,
    description: Option<String>,
    pm_agent_id: String,
    members: Option<Vec<SquadMemberBody>>,
}

async fn create_squad(
    State(state): State<AppState>,
    body: Result<Json<CreateSquadBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    let members = body
        .members
        .unwrap_or_default()
        .into_iter()
        .map(|member| crate::squad::MemberInput {
            agent_id: member.agent_id,
            role: member.role.unwrap_or_default(),
        })
        .collect::<Vec<_>>();
    match crate::squad::create_squad(
        &db.conn,
        &workspace_id,
        &body.name,
        body.description.as_deref().unwrap_or(""),
        &body.pm_agent_id,
        &members,
    ) {
        Ok(squad) => (StatusCode::CREATED, Json(squad)).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PatchSquadBody {
    name: Option<String>,
    description: Option<String>,
    pm_agent_id: Option<String>,
    archived: Option<bool>,
    daemon_id: Option<String>,
    main_project_id: Option<String>,
}

async fn patch_squad(
    State(state): State<AppState>,
    AxumPath(squad_id): AxumPath<String>,
    body: Result<Json<PatchSquadBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match crate::squad::patch_squad(
        &db.conn,
        &workspace_id,
        &squad_id,
        crate::squad::SquadPatch {
            name: body.name,
            description: body.description,
            pm_agent_id: body.pm_agent_id,
            archived: body.archived,
            daemon_id: body.daemon_id,
            main_project_id: body.main_project_id.map(|value| {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                }
            }),
        },
    ) {
        Ok(squad) => Json(squad).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn add_squad_member(
    State(state): State<AppState>,
    AxumPath(squad_id): AxumPath<String>,
    body: Result<Json<SquadMemberBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    let _ = (workspace_id, squad_id, body);
    crate::error::Fail::bad("只有 PM 能拉人").into_response()
}

async fn remove_squad_member(
    State(state): State<AppState>,
    AxumPath((squad_id, agent_id)): AxumPath<(String, String)>,
) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    let _ = (workspace_id, squad_id, agent_id);
    crate::error::Fail::bad("只有 PM 能移出").into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SquadTaskBody {
    title: String,
    description: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LaunchSquadBody {
    tasks: Option<Vec<SquadTaskBody>>,
}

async fn launch_squad(
    State(state): State<AppState>,
    AxumPath(squad_id): AxumPath<String>,
    body: Result<Json<LaunchSquadBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    let tasks = body
        .tasks
        .unwrap_or_default()
        .into_iter()
        .map(|task| crate::squad::TaskInput {
            title: task.title,
            description: task.description.unwrap_or_default(),
        })
        .collect::<Vec<_>>();
    match crate::squad::launch(&db.conn, &workspace_id, &squad_id, &tasks) {
        Ok(run) => (StatusCode::CREATED, Json(run)).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn pause_squad(State(state): State<AppState>, AxumPath(squad_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match crate::squad::pause_squad(&db.conn, &workspace_id, &squad_id) {
        Ok(squad) => {
            state.squad_changed.send_replace(());
            Json(squad).into_response()
        }
        Err(err) => err.into_response(),
    }
}

async fn resume_squad(State(state): State<AppState>, AxumPath(squad_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match crate::squad::resume_squad(&db.conn, &workspace_id, &squad_id) {
        Ok(squad) => {
            state.squad_changed.send_replace(());
            Json(squad).into_response()
        }
        Err(err) => err.into_response(),
    }
}

async fn get_squad_chat(State(state): State<AppState>, AxumPath(squad_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    match crate::squad::chat_view(&db.conn, &db.workspace_id, &squad_id) {
        Ok(view) => Json(view).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn stream_squad_chat(
    State(state): State<AppState>,
    AxumPath(squad_id): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    let token = auth::bearer_from_header(
        headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok()),
    );
    let changes = state.squad_changed.subscribe();
    let stream = futures_util::stream::unfold(
        (state, token, squad_id, changes, None::<String>),
        |(state, token, squad_id, mut changes, previous)| async move {
            loop {
                if previous.is_some() {
                    if tokio::time::timeout(Duration::from_secs(15), changes.changed()).await.is_ok() {
                        tokio::time::sleep(Duration::from_millis(80)).await;
                        changes.borrow_and_update();
                    }
                }
                let snapshot = {
                    let db = state.db.lock().expect("db");
                    auth::resolve_access(&db.conn, token.as_deref()).ok().flatten()?;
                    let view = crate::squad::chat_view(&db.conn, &db.workspace_id, &squad_id).ok()?;
                    serde_json::to_string(&view).ok()?
                };
                if previous.as_ref() != Some(&snapshot) {
                    return Some((
                        Ok::<_, Infallible>(Event::default().data(&snapshot)),
                        (state, token, squad_id, changes, Some(snapshot)),
                    ));
                }
            }
        },
    );
    let mut response = Sse::new(stream).keep_alive(KeepAlive::default()).into_response();
    response.headers_mut().insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
    response.headers_mut().insert("x-accel-buffering", "no".parse().unwrap());
    response
}

async fn send_squad_chat(
    State(state): State<AppState>,
    AxumPath(squad_id): AxumPath<String>,
    request: Request,
) -> Response {
    let parsed = parse_named_chat_send(request, &state, ChatTextField::Content).await;
    let (text, files, skill_id) = match parsed {
        Ok(value) => value,
        Err(response) => return response,
    };
    let db = state.db.lock().expect("db");
    let dir = db.attachment_root.clone();
    match crate::squad::chat_send_files(
        &db.conn,
        &dir,
        &db.workspace_id,
        &squad_id,
        &text,
        skill_id.as_deref(),
        &files,
    ) {
        Ok(view) => {
            state.squad_changed.send_replace(());
            Json(view).into_response()
        }
        Err(err) => err.into_response(),
    }
}

async fn get_squad_run(State(state): State<AppState>, AxumPath(run_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match crate::squad::get_run(&db.conn, &workspace_id, &run_id) {
        Ok(run) => Json(run).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn add_squad_task(
    State(state): State<AppState>,
    AxumPath(run_id): AxumPath<String>,
    body: Result<Json<SquadTaskBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match crate::squad::add_task(
        &db.conn,
        &workspace_id,
        &run_id,
        &body.title,
        body.description.as_deref().unwrap_or(""),
    ) {
        Ok(run) => (StatusCode::CREATED, Json(run)).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn stop_squad_run(State(state): State<AppState>, AxumPath(run_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match crate::squad::stop_run(&db.conn, &workspace_id, &run_id) {
        Ok(run) => Json(run).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatAgentBody {
    runtime_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatMessageBody {
    body: String,
    #[serde(default)]
    skill_id: Option<String>,
}

async fn get_chat(State(state): State<AppState>) -> Response {
    let db = state.db.lock().expect("db");
    match crate::chat::view(&db.conn) {
        Ok(view) => Json(view).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn stream_chat(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let token = auth::bearer_from_header(
        headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok()),
    );
    let changes = state.chat_changed.subscribe();
    let stream = futures_util::stream::unfold(
        (state, token, changes, None::<String>),
        |(state, token, mut changes, previous)| async move {
            loop {
                if previous.is_some() {
                    // Coalesce bursts of small ACP chunks. Refresh status and auth
                    // periodically even when there is no chat activity.
                    if tokio::time::timeout(Duration::from_secs(15), changes.changed()).await.is_ok() {
                        tokio::time::sleep(Duration::from_millis(80)).await;
                        changes.borrow_and_update();
                    }
                }
                let snapshot = {
                    let db = state.db.lock().expect("db");
                    auth::resolve_access(&db.conn, token.as_deref()).ok().flatten()?;
                    let view = crate::chat::view(&db.conn).ok()?;
                    serde_json::to_string(&view).ok()?
                };
                if previous.as_ref() != Some(&snapshot) {
                    return Some((
                        Ok::<_, Infallible>(Event::default().data(&snapshot)),
                        (state, token, changes, Some(snapshot)),
                    ));
                }
            }
        },
    );
    let mut response = Sse::new(stream).keep_alive(KeepAlive::default()).into_response();
    response.headers_mut().insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
    response.headers_mut().insert("x-accel-buffering", "no".parse().unwrap());
    response
}

async fn ensure_chat_agent(
    State(state): State<AppState>,
    body: Result<Json<ChatAgentBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match crate::chat::ensure_agent(&db.conn, &body.runtime_id) {
        Ok(view) => {
            state.chat_changed.send_replace(());
            Json(view).into_response()
        }
        Err(err) => err.into_response(),
    }
}

async fn send_chat_message(State(state): State<AppState>, request: Request) -> Response {
    let multipart = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .starts_with("multipart/");
    let parsed = if multipart {
        parse_chat_multipart(request).await
    } else {
        match Json::<ChatMessageBody>::from_request(request, &state).await {
            Ok(Json(body)) => Ok((body.body, Vec::new(), body.skill_id)),
            Err(_) => Err(json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误")),
        }
    };
    let (text, files, skill_id) = match parsed {
        Ok(value) => value,
        Err(response) => return response,
    };
    let db = state.db.lock().expect("db");
    let dir = db.attachment_root.clone();
    let plain = files.is_empty() && skill_id.as_deref().map(str::trim).unwrap_or("").is_empty();
    let saved = if plain {
        crate::chat::send(&db.conn, &text)
    } else {
        crate::chat::send_with(&db.conn, &dir, &text, &files, skill_id.as_deref())
    };
    match saved {
        Ok(view) => {
            state.chat_changed.send_replace(());
            Json(view).into_response()
        }
        Err(err) => err.into_response(),
    }
}

async fn parse_chat_multipart(
    request: Request,
) -> Result<(String, Vec<crate::chat::IncomingFile>, Option<String>), Response> {
    let mut multipart = Multipart::from_request(request, &())
        .await
        .map_err(|_| json_error(StatusCode::BAD_REQUEST, "bad_request", "附件无法读取"))?;
    let mut body = String::new();
    let mut skill_id = None;
    let mut files = Vec::new();
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(_) => return Err(json_error(StatusCode::BAD_REQUEST, "bad_request", "附件无法读取")),
        };
        match field.name().unwrap_or("") {
            "body" | "content" => body = field.text().await.unwrap_or_default(),
            "skillId" => skill_id = Some(field.text().await.unwrap_or_default()),
            "file" | "files" => {
                let name = field.file_name().unwrap_or("file").to_string();
                let mime = field.content_type().unwrap_or("application/octet-stream").to_string();
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|_| json_error(StatusCode::BAD_REQUEST, "bad_request", "附件无法读取"))?
                    .to_vec();
                files.push(crate::chat::IncomingFile { name, mime, bytes });
            }
            _ => {}
        }
    }
    Ok((body, files, skill_id))
}

#[derive(Clone, Copy)]
enum ChatTextField {
    Body,
    Content,
}

async fn parse_named_chat_send(
    request: Request,
    state: &AppState,
    field: ChatTextField,
) -> Result<(String, Vec<crate::chat::IncomingFile>, Option<String>), Response> {
    let multipart = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .starts_with("multipart/");
    if multipart {
        return parse_chat_multipart(request).await;
    }
    match Json::<Value>::from_request(request, state).await {
        Ok(Json(body)) => {
            let text = match field {
                ChatTextField::Body => body.get("body").and_then(|value| value.as_str()).unwrap_or(""),
                ChatTextField::Content => body
                    .get("content")
                    .and_then(|value| value.as_str())
                    .unwrap_or(""),
            };
            let skill_id = body
                .get("skillId")
                .and_then(|value| value.as_str())
                .map(str::to_string);
            Ok((text.to_string(), Vec::new(), skill_id))
        }
        Err(_) => Err(json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误")),
    }
}

async fn get_chat_attachment(State(state): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    let dir = db.attachment_root.clone();
    let legacy = crate::chat::legacy_attachment_dir(&db.path);
    match crate::chat::read_attachment_with_legacy(&db.conn, &dir, &legacy, &id) {
        Ok((mime, name, bytes)) => attachment_response(mime, name, bytes),
        Err(err) => err.into_response(),
    }
}

fn attachment_response(mime: String, name: String, bytes: Vec<u8>) -> Response {
    let safe = name.replace(['"', '\\', '\r', '\n'], "_");
    let mut response = bytes.into_response();
    if let Ok(value) = axum::http::HeaderValue::from_str(&mime) {
        response.headers_mut().insert(header::CONTENT_TYPE, value);
    }
    if let Ok(value) = axum::http::HeaderValue::from_str(&format!("inline; filename=\"{safe}\"")) {
        response.headers_mut().insert(header::CONTENT_DISPOSITION, value);
    }
    response
}

fn task_attachment_file_response(mime: String, name: String, bytes: Vec<u8>) -> Response {
    let mut response = bytes.into_response();
    if let Ok(value) = axum::http::HeaderValue::from_str(&mime) {
        response.headers_mut().insert(header::CONTENT_TYPE, value);
    }
    let disposition = crate::task_attachments::content_disposition(&mime, &name);
    if let Ok(value) = axum::http::HeaderValue::from_str(&disposition) {
        response.headers_mut().insert(header::CONTENT_DISPOSITION, value);
    }
    response
}

async fn get_public_task_attachment(
    State(state): State<AppState>,
    AxumPath(attachment_id): AxumPath<String>,
) -> Response {
    let db = state.db.lock().expect("db");
    let root = db.task_attachment_root.clone();
    match crate::task_attachments::read_public(&db.conn, &root, &attachment_id) {
        Ok((mime, name, bytes)) => task_attachment_file_response(mime, name, bytes),
        Err(err) => err.into_response(),
    }
}

async fn list_task_attachments(
    State(state): State<AppState>,
    AxumPath(task_id): AxumPath<String>,
) -> Response {
    let db = state.db.lock().expect("db");
    match crate::task_attachments::list(&db.conn, &task_id) {
        Ok(attachments) => Json(json!({ "attachments": attachments })).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn parse_task_attachment_multipart(
    request: Request,
) -> Result<Vec<crate::chat::IncomingFile>, Response> {
    let mut multipart = Multipart::from_request(request, &())
        .await
        .map_err(|_| json_error(StatusCode::BAD_REQUEST, "bad_request", "附件无法读取"))?;
    let mut files = Vec::new();
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(_) => return Err(json_error(StatusCode::BAD_REQUEST, "bad_request", "附件无法读取")),
        };
        match field.name().unwrap_or("") {
            "file" | "files" => {
                let name = field.file_name().unwrap_or("file").to_string();
                let mime = field.content_type().unwrap_or("application/octet-stream").to_string();
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|_| json_error(StatusCode::BAD_REQUEST, "bad_request", "附件无法读取"))?
                    .to_vec();
                files.push(crate::chat::IncomingFile { name, mime, bytes });
            }
            _ => {}
        }
    }
    Ok(files)
}

async fn upload_task_attachments(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
    AxumPath(task_id): AxumPath<String>,
    request: Request,
) -> Response {
    let files = match parse_task_attachment_multipart(request).await {
        Ok(files) => files,
        Err(response) => return response,
    };
    let db = state.db.lock().expect("db");
    let root = db.task_attachment_root.clone();
    match crate::task_attachments::upload(&db.conn, &root, &task_id, &files, Some(&user.id)) {
        Ok(attachments) => (StatusCode::CREATED, Json(json!({ "attachments": attachments }))).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn get_task_attachment(
    State(state): State<AppState>,
    AxumPath((task_id, attachment_id)): AxumPath<(String, String)>,
) -> Response {
    let db = state.db.lock().expect("db");
    let root = db.task_attachment_root.clone();
    match crate::task_attachments::detail(&db.conn, &root, &task_id, &attachment_id) {
        Ok(detail) => Json(detail).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
struct TaskAttachmentIds {
    task_id: String,
    attachment_id: String,
}

async fn delete_task_attachment(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
    AxumPath(ids): AxumPath<TaskAttachmentIds>,
) -> Response {
    let db = state.db.lock().expect("db");
    match crate::task_attachments::delete(&db.conn, &ids.task_id, &ids.attachment_id, Some(&user.id)) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "not_found", "附件不存在"),
        Err(err) => err.into_response(),
    }
}

async fn list_runtimes(State(state): State<AppState>) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = match agents::shared_workspace(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match agents::list_runtimes(&db.conn, &workspace_id) {
        Ok(rows) => Json(json!({ "runtimes": rows })).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeBody {
    provider: String,
    name: String,
    version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegisterBody {
    daemon_id: String,
    device_name: String,
    runtimes: Vec<RuntimeBody>,
}

async fn daemon_register(
    State(state): State<AppState>,
    axum::Extension(CurrentDaemon(auth)): axum::Extension<CurrentDaemon>,
    body: Result<Json<RegisterBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let inputs: Vec<agents::RuntimeInput<'_>> = body
        .runtimes
        .iter()
        .map(|runtime| agents::RuntimeInput {
            provider: &runtime.provider,
            name: &runtime.name,
            version: &runtime.version,
        })
        .collect();
    let db = state.db.lock().expect("db");
    match agents::register(&db.conn, &auth, &body.daemon_id, &body.device_name, &inputs) {
        Ok(rows) => Json(json!({ "runtimes": rows })).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DaemonIdBody {
    daemon_id: String,
}

async fn daemon_recover(
    State(state): State<AppState>,
    axum::Extension(CurrentDaemon(auth)): axum::Extension<CurrentDaemon>,
    body: Result<Json<DaemonIdBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match agents::recover_interrupted(&db.conn, &auth, &body.daemon_id) {
        Ok(interrupted) => {
            if interrupted > 0 {
                state.chat_changed.send_replace(());
            }
            Json(json!({ "interrupted": interrupted })).into_response()
        }
        Err(err) => err.into_response(),
    }
}

async fn daemon_heartbeat(
    State(state): State<AppState>,
    axum::Extension(CurrentDaemon(auth)): axum::Extension<CurrentDaemon>,
    body: Result<Json<DaemonIdBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match agents::heartbeat(&db.conn, &auth, &body.daemon_id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => err.into_response(),
    }
}

async fn daemon_claim(
    State(state): State<AppState>,
    axum::Extension(CurrentDaemon(auth)): axum::Extension<CurrentDaemon>,
    body: Result<Json<DaemonIdBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let mut db = state.db.lock().expect("db");
    match agents::claim(&mut db.conn, &auth, &body.daemon_id) {
        Ok(Some(task)) => {
            if task.kind == "chat" {
                state.chat_changed.send_replace(());
            }
            if task.kind == "squad" {
                state.squad_changed.send_replace(());
            }
            Json(task).into_response()
        }
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FinishBody {
    run_id: String,
    ok: bool,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    share_files: Vec<crate::squad::ShareFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatEventsBody {
    run_id: String,
    events: Vec<ChatEventBody>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatEventBody {
    seq: i64,
    kind: String,
    #[serde(default)]
    tool: Option<String>,
    #[serde(default)]
    content: String,
    #[serde(default)]
    input_json: Option<String>,
}

async fn daemon_chat_events(
    State(state): State<AppState>,
    axum::Extension(CurrentDaemon(auth)): axum::Extension<CurrentDaemon>,
    body: Result<Json<ChatEventsBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let events: Vec<crate::chat::ChatEventInput> = body
        .events
        .into_iter()
        .map(|event| crate::chat::ChatEventInput {
            seq: event.seq,
            kind: event.kind,
            tool: event.tool,
            content: event.content,
            input_json: event.input_json,
        })
        .collect();
    let db = state.db.lock().expect("db");
    match crate::chat::append_events(&db.conn, &auth, &body.run_id, &events) {
        Ok(()) => {
            state.chat_changed.send_replace(());
            StatusCode::NO_CONTENT.into_response()
        }
        Err(err) if err.status == 404 => match crate::squad::append_events(&db.conn, &auth, &body.run_id, &events) {
            Ok(()) => {
                state.squad_changed.send_replace(());
                StatusCode::NO_CONTENT.into_response()
            }
            Err(err) => err.into_response(),
        },
        Err(err) => err.into_response(),
    }
}

async fn daemon_acp_state(
    State(state): State<AppState>,
    axum::Extension(CurrentDaemon(auth)): axum::Extension<CurrentDaemon>,
    AxumPath(agent_id): AxumPath<String>,
) -> Response {
    let db = state.db.lock().expect("db");
    match agents::acp_state(&db.conn, &auth.workspace_id, &agent_id) {
        Ok(value) => Json(value).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AcpRecordBody {
    #[serde(default)]
    session_id: Option<String>,
    connection_count: i64,
}

async fn daemon_record_acp(
    State(state): State<AppState>,
    axum::Extension(CurrentDaemon(auth)): axum::Extension<CurrentDaemon>,
    AxumPath(agent_id): AxumPath<String>,
    body: Result<Json<AcpRecordBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match agents::record_acp(
        &db.conn,
        &auth.workspace_id,
        &agent_id,
        body.session_id.as_deref(),
        body.connection_count,
    ) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => err.into_response(),
    }
}

async fn daemon_finish(
    State(state): State<AppState>,
    axum::Extension(CurrentDaemon(auth)): axum::Extension<CurrentDaemon>,
    AxumPath(task_id): AxumPath<String>,
    body: Result<Json<FinishBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match agents::finish_with_share(
        &db.conn,
        &auth,
        &task_id,
        &body.run_id,
        body.ok,
        &body.summary,
        &body.share_files,
    ) {
        Ok(()) => {
            if task_id == crate::chat::SESSION_ID {
                state.chat_changed.send_replace(());
            } else {
                state.squad_changed.send_replace(());
            }
            StatusCode::NO_CONTENT.into_response()
        }
        Err(err) => err.into_response(),
    }
}

async fn workspace(State(state): State<AppState>) -> Response {
    let db = state.db.lock().expect("db");
    match store::workspace(&db.conn, &db.workspace_id) {
        Ok(value) => Json(value).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn list_projects(State(state): State<AppState>) -> Response {
    let db = state.db.lock().expect("db");
    match store::list_projects(&db.conn, &db.workspace_id) {
        Ok(projects) => Json(json!({ "projects": projects })).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateProjectBody {
    name: String,
    slug: Option<String>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    work_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PatchProjectBody {
    description: Option<String>,
    work_path: Option<String>,
    #[serde(default, deserialize_with = "present_agent_id")]
    agent_id: Option<Option<String>>,
}

fn present_agent_id<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    Ok(Some(value.and_then(|text| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })))
}

async fn create_project(
    State(state): State<AppState>,
    body: Result<Json<CreateProjectBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match store::create_project(
        &db.conn,
        &db.workspace_id,
        &body.name,
        body.slug.as_deref(),
        &body.description,
        &body.work_path,
    ) {
        Ok(project) => (StatusCode::CREATED, Json(project)).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn patch_project(
    State(state): State<AppState>,
    AxumPath(project_id): AxumPath<String>,
    body: Result<Json<PatchProjectBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    if let Some(agent_id) = body.agent_id.as_ref() {
        if let Err(err) = crate::project_chat::set_agent(
            &db.conn,
            &db.workspace_id,
            &project_id,
            agent_id.as_deref(),
        ) {
            return err.into_response();
        }
    }
    match store::patch_project(
        &db.conn,
        &db.workspace_id,
        &project_id,
        body.description.as_deref(),
        body.work_path.as_deref(),
    ) {
        Ok(project) => Json(project).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn get_project_chat(State(state): State<AppState>, AxumPath(project_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    match crate::project_chat::view(&db.conn, &db.workspace_id, &project_id) {
        Ok(view) => Json(view).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn send_project_chat(
    State(state): State<AppState>,
    AxumPath(project_id): AxumPath<String>,
    request: Request,
) -> Response {
    let parsed = parse_named_chat_send(request, &state, ChatTextField::Content).await;
    let (text, files, skill_id) = match parsed {
        Ok(value) => value,
        Err(response) => return response,
    };
    let db = state.db.lock().expect("db");
    let dir = db.attachment_root.clone();
    match crate::project_chat::send_with(
        &db.conn,
        &dir,
        &db.workspace_id,
        &project_id,
        &text,
        skill_id.as_deref(),
        &files,
    ) {
        Ok(view) => Json(view).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn work_item_projects(State(state): State<AppState>) -> Result<Json<Value>, crate::Fail> {
    let db = state.db.lock().expect("db");
    let projects: Vec<_> = store::list_projects(&db.conn, &db.workspace_id)?
        .into_iter()
        .map(|project| json!({ "id": project.id, "name": project.name, "description": project.description }))
        .collect();
    Ok(Json(json!({ "projects": projects })))
}

async fn work_item_context(
    State(state): State<AppState>,
    AxumPath(project_id): AxumPath<String>,
) -> Result<Json<Value>, crate::Fail> {
    let db = state.db.lock().expect("db");
    let project = store::get_project(&db.conn, &db.workspace_id, &project_id)?
        .filter(|project| !project.archived)
        .ok_or_else(|| crate::Fail::not_found("项目不存在"))?;
    let themes = store::list_themes(&db.conn, &project_id)?;
    let labels = store::list_labels(&db.conn, &db.workspace_id)?;
    Ok(Json(json!({ "project": project, "themes": themes, "labels": labels })))
}

async fn delete_project(State(state): State<AppState>, AxumPath(project_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    match store::archive_project(&db.conn, &db.workspace_id, &project_id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "not_found", "项目不存在"),
        Err(err) => err.into_response(),
    }
}

async fn board(State(state): State<AppState>, AxumPath(project_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    match store::get_board(&db.conn, &db.workspace_id, &project_id) {
        Ok(Some(board)) => Json(board).into_response(),
        Ok(None) => json_error(StatusCode::NOT_FOUND, "not_found", "项目不存在"),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
struct CreateThemeBody {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    scenarios: String,
}

#[derive(Deserialize)]
struct PatchThemeBody {
    name: Option<String>,
    description: Option<String>,
    scenarios: Option<String>,
}

async fn create_theme(
    State(state): State<AppState>,
    AxumPath(project_id): AxumPath<String>,
    body: Result<Json<CreateThemeBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match store::create_theme(
        &db.conn, &db.workspace_id, &project_id, &body.name, &body.description, &body.scenarios,
    ) {
        Ok(theme) => (StatusCode::CREATED, Json(theme)).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn patch_theme(
    State(state): State<AppState>,
    AxumPath(theme_id): AxumPath<String>,
    body: Result<Json<PatchThemeBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match store::patch_theme(
        &db.conn, &db.workspace_id, &theme_id, body.name.as_deref(),
        body.description.as_deref(), body.scenarios.as_deref(),
    ) {
        Ok(theme) => Json(theme).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
struct DeleteThemeQuery {
    mode: Option<String>,
}

async fn delete_theme(
    State(state): State<AppState>,
    AxumPath(theme_id): AxumPath<String>,
    Query(query): Query<DeleteThemeQuery>,
) -> Response {
    let mode = query.mode.as_deref().unwrap_or("");
    let db = state.db.lock().expect("db");
    match store::delete_theme(&db.conn, &db.workspace_id, &theme_id, mode) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateTaskBody {
    title: String,
    column_id: Option<String>,
    parent_id: Option<String>,
    priority: Option<String>,
    label_ids: Option<Vec<String>>,
    start_at: Option<String>,
    due_at: Option<String>,
    description_md: Option<String>,
    agent_id: Option<String>,
    squad_id: Option<String>,
    theme_id: Option<String>,
}

async fn create_task(
    State(state): State<AppState>,
    AxumPath(project_id): AxumPath<String>,
    body: Result<Json<CreateTaskBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match store::get_project(&db.conn, &db.workspace_id, &project_id) {
        Ok(Some(project)) if !project.archived => {}
        Ok(_) => return json_error(StatusCode::NOT_FOUND, "not_found", "项目不存在"),
        Err(err) => return err.into_response(),
    }
    let columns = match store::list_columns(&db.conn, &db.workspace_id) {
        Ok(columns) => columns,
        Err(err) => return err.into_response(),
    };
    let Some(todo) = columns.iter().find(|column| column.key == "todo") else {
        return json_error(StatusCode::BAD_REQUEST, "internal", "缺少待办列");
    };
    let labels = body.label_ids.clone().unwrap_or_default();
    let tx = match db.conn.unchecked_transaction() {
        Ok(tx) => tx,
        Err(err) => return crate::Fail::internal(err.to_string()).into_response(),
    };
    match store::create_task(
        &tx,
        &project_id,
        &todo.id,
        store::CreateTask {
            title: &body.title,
            column_id: body.column_id.as_deref(),
            parent_id: body.parent_id.as_deref(),
            priority: body.priority.as_deref(),
            label_ids: &labels,
            start_at: body.start_at.as_deref(),
            due_at: body.due_at.as_deref(),
            description_md: body.description_md.as_deref(),
            agent_id: body.agent_id.as_deref(),
            squad_id: body.squad_id.as_deref(),
            theme_id: body.theme_id.as_deref(),
        },
    ) {
        Ok(task) => match tx.commit() {
            Ok(()) => (StatusCode::CREATED, Json(task)).into_response(),
            Err(err) => crate::Fail::internal(err.to_string()).into_response(),
        },
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
struct TaskListQuery {
    overdue: Option<String>,
    project_id: Option<String>,
    label_id: Option<String>,
    priority: Option<String>,
    title: Option<String>,
}

async fn list_tasks(State(state): State<AppState>, Query(query): Query<TaskListQuery>) -> Response {
    if let Some(priority) = &query.priority {
        if !matches!(priority.as_str(), "none" | "urgent" | "high" | "medium" | "low") {
            return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
        }
    }
    let overdue = matches!(query.overdue.as_deref(), Some("true") | Some("1"));
    let db = state.db.lock().expect("db");
    match store::list_tasks(
        &db.conn,
        &db.workspace_id,
        store::TaskListQuery {
            overdue,
            project_id: query.project_id.as_deref(),
            label_id: query.label_id.as_deref(),
            priority: query.priority.as_deref(),
            title: query.title.as_deref(),
        },
    ) {
        Ok(tasks) => Json(json!({ "tasks": tasks })).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn get_task(State(state): State<AppState>, AxumPath(task_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    match store::get_task(&db.conn, &task_id) {
        Ok(Some(task)) => Json(task).into_response(),
        Ok(None) => json_error(StatusCode::NOT_FOUND, "not_found", "任务不存在"),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PatchTaskBody {
    title: Option<String>,
    description_md: Option<String>,
    priority: Option<String>,
    #[serde(default)]
    start_at: Option<Option<String>>,
    #[serde(default)]
    due_at: Option<Option<String>>,
    column_id: Option<String>,
    label_ids: Option<Vec<String>>,
    #[serde(default)]
    parent_id: Option<Option<String>>,
    #[serde(default)]
    agent_id: Option<Option<String>>,
    #[serde(default)]
    squad_id: Option<Option<String>>,
}

async fn patch_task(
    State(state): State<AppState>,
    AxumPath(task_id): AxumPath<String>,
    body: Result<Json<PatchTaskBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    let labels = body.label_ids.clone();
    let tx = match db.conn.unchecked_transaction() {
        Ok(tx) => tx,
        Err(err) => return crate::Fail::internal(err.to_string()).into_response(),
    };
    match store::patch_task(
        &tx,
        &task_id,
        PatchTask {
            title: body.title.as_deref(),
            description_md: body.description_md.as_deref(),
            priority: body.priority.as_deref(),
            start_at: body.start_at.as_ref().map(|value| value.as_deref()),
            due_at: body.due_at.as_ref().map(|value| value.as_deref()),
            column_id: body.column_id.as_deref(),
            label_ids: labels.as_deref(),
            parent_id: body.parent_id.as_ref().map(|value| value.as_deref()),
            agent_id: body.agent_id.as_ref().map(|value| value.as_deref()),
            squad_id: body.squad_id.as_ref().map(|value| value.as_deref()),
        },
    ) {
        Ok(task) => match tx.commit() {
            Ok(()) => Json(task).into_response(),
            Err(err) => crate::Fail::internal(err.to_string()).into_response(),
        },
        Err(err) => err.into_response(),
    }
}

async fn execute_task(State(state): State<AppState>, AxumPath(task_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = match shared_workspace_id(&db.conn) {
        Ok(id) => id,
        Err(err) => return err.into_response(),
    };
    match crate::squad::execute_board_task(&db.conn, &workspace_id, &task_id) {
        Ok(result) => Json(result).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn delete_task(State(state): State<AppState>, AxumPath(task_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    match store::soft_delete_task(&db.conn, &task_id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "not_found", "任务不存在"),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MoveBody {
    column_id: Option<String>,
    #[serde(default)]
    parent_id: Option<Option<String>>,
    sort_order: Option<i64>,
    theme_id: Option<String>,
}

async fn move_task(
    State(state): State<AppState>,
    AxumPath(task_id): AxumPath<String>,
    body: Result<Json<MoveBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match store::move_task(
        &db.conn,
        &task_id,
        MoveTask {
            column_id: body.column_id.as_deref(),
            parent_id: body.parent_id.as_ref().map(|value| value.as_deref()),
            sort_order: body.sort_order,
            theme_id: body.theme_id.as_deref(),
        },
    ) {
        Ok(task) => Json(task).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
struct ActivityQuery {
    order: Option<String>,
}

async fn activities(
    State(state): State<AppState>,
    AxumPath(task_id): AxumPath<String>,
    Query(query): Query<ActivityQuery>,
) -> Response {
    if let Some(order) = &query.order {
        if order != "asc" && order != "desc" {
            return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
        }
    }
    let db = state.db.lock().expect("db");
    if matches!(store::get_task(&db.conn, &task_id), Ok(None)) {
        return json_error(StatusCode::NOT_FOUND, "not_found", "任务不存在");
    }
    let desc = query.order.as_deref() != Some("asc");
    match store::list_activities(&db.conn, &task_id, desc) {
        Ok(activities) => Json(json!({ "activities": activities })).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn list_comments(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
    AxumPath(task_id): AxumPath<String>,
) -> Response {
    let db = state.db.lock().expect("db");
    match store::list_comments(&db.conn, &task_id, &user.id) {
        Ok(comments) => Json(json!({ "comments": comments })).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommentBody {
    body_md: String,
    parent_id: Option<String>,
}

async fn create_comment(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
    AxumPath(task_id): AxumPath<String>,
    body: Result<Json<CommentBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match store::create_comment(
        &db.conn,
        &task_id,
        &user,
        &body.body_md,
        body.parent_id.as_deref(),
    ) {
        Ok(comment) => (StatusCode::CREATED, Json(comment)).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
struct CommentIds {
    task_id: String,
    comment_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PatchCommentBody {
    body_md: String,
}

async fn patch_comment(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
    AxumPath(ids): AxumPath<CommentIds>,
    body: Result<Json<PatchCommentBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match store::patch_comment(&db.conn, &ids.task_id, &ids.comment_id, &user, &body.body_md) {
        Ok(comment) => Json(comment).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn delete_comment(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
    AxumPath(ids): AxumPath<CommentIds>,
) -> Response {
    let db = state.db.lock().expect("db");
    match store::delete_comment(&db.conn, &ids.task_id, &ids.comment_id, &user) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "not_found", "评论不存在"),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
struct ReactionIds {
    task_id: String,
    comment_id: String,
    emoji: String,
}

async fn add_reaction(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
    AxumPath(ids): AxumPath<ReactionIds>,
) -> Response {
    let db = state.db.lock().expect("db");
    match store::add_reaction(&db.conn, &ids.task_id, &ids.comment_id, &user, &ids.emoji) {
        Ok(comment) => Json(comment).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn remove_reaction(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
    AxumPath(ids): AxumPath<ReactionIds>,
) -> Response {
    let db = state.db.lock().expect("db");
    match store::remove_reaction(&db.conn, &ids.task_id, &ids.comment_id, &user, &ids.emoji) {
        Ok(comment) => Json(comment).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn list_labels(State(state): State<AppState>) -> Response {
    let db = state.db.lock().expect("db");
    match store::list_labels(&db.conn, &db.workspace_id) {
        Ok(labels) => Json(json!({ "labels": labels })).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
struct LabelBody {
    name: String,
    color: Option<String>,
    #[serde(default)]
    description: String,
}

async fn create_label(
    State(state): State<AppState>,
    body: Result<Json<LabelBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match store::create_label(
        &db.conn,
        &db.workspace_id,
        &body.name,
        body.color.as_deref().unwrap_or("#6b7280"),
        &body.description,
    ) {
        Ok(label) => (StatusCode::CREATED, Json(label)).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
struct LabelPatch {
    name: Option<String>,
    color: Option<String>,
    description: Option<String>,
}

async fn patch_label(
    State(state): State<AppState>,
    AxumPath(label_id): AxumPath<String>,
    body: Result<Json<LabelPatch>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match store::patch_label(
        &db.conn,
        &db.workspace_id,
        &label_id,
        body.name.as_deref(),
        body.color.as_deref(),
        body.description.as_deref(),
    ) {
        Ok(label) => Json(label).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn delete_label(State(state): State<AppState>, AxumPath(label_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    match store::delete_label(&db.conn, &db.workspace_id, &label_id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "not_found", "标签不存在"),
        Err(err) => err.into_response(),
    }
}

fn catalog_routes(path: &str, catalog: Catalog) -> Router<AppState> {
    Router::new()
        .route(path, get(list_catalog).post(create_catalog_entry))
        .route(&format!("{path}/{{id}}"), get(get_catalog_entry).put(update_catalog_entry).delete(delete_catalog_entry))
        .layer(Extension(catalog))
}

async fn get_skill_files(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<SkillFiles>, crate::Fail> {
    let db = state.db.lock().expect("db");
    catalog_assets::skill_files(&db, &id).map(Json)
}

async fn import_skill(
    State(state): State<AppState>,
    body: Result<Json<SkillImport>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<catalog::Entry>), crate::Fail> {
    let Json(body) = body.map_err(|_| crate::Fail::bad("Skill 导入数据无效或过大"))?;
    let db = state.db.lock().expect("db");
    let entry = catalog_assets::import_skill(&db, body)?;
    Ok((StatusCode::CREATED, Json(entry)))
}

async fn import_mcp(
    State(state): State<AppState>,
    body: Result<Json<McpImport>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<catalog::Entry>), crate::Fail> {
    let Json(body) = body.map_err(|_| crate::Fail::bad("请输入有效的 STDIO 或 HTTP 配置"))?;
    let db = state.db.lock().expect("db");
    let entry = catalog_assets::import_mcp(&db, body)?;
    Ok((StatusCode::CREATED, Json(entry)))
}

async fn put_skill_files(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Result<Json<SkillFiles>, axum::extract::rejection::JsonRejection>,
) -> Result<StatusCode, crate::Fail> {
    let Json(body) = body.map_err(|_| crate::Fail::bad("Skill 文件数据无效或过大"))?;
    let db = state.db.lock().expect("db");
    catalog_assets::replace_skill_files(&db, &id, &body)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_mcp_configuration(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Option<McpConfig>>, crate::Fail> {
    let db = state.db.lock().expect("db");
    catalog_assets::mcp_config(&db, &id).map(Json)
}

async fn put_mcp_configuration(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    body: Result<Json<McpConfig>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<McpConfig>, crate::Fail> {
    let Json(body) = body.map_err(|_| crate::Fail::bad("请输入有效的 STDIO 或 HTTP 配置"))?;
    let db = state.db.lock().expect("db");
    catalog_assets::replace_mcp_config(&db, &id, &body).map(Json)
}

async fn get_catalog_entry(
    State(state): State<AppState>,
    Extension(catalog): Extension<Catalog>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<catalog::Entry>, crate::Fail> {
    let db = state.db.lock().expect("db");
    catalog::get(&db.conn, catalog, &db.workspace_id, &id).map(Json)
}

async fn list_catalog(
    State(state): State<AppState>,
    Extension(catalog): Extension<Catalog>,
) -> Result<Json<Value>, crate::Fail> {
    let db = state.db.lock().expect("db");
    let entries = catalog::list(&db.conn, catalog, &db.workspace_id)?;
    Ok(Json(json!({ "entries": entries })))
}

async fn create_catalog_entry(
    State(state): State<AppState>,
    Extension(catalog): Extension<Catalog>,
    body: Result<Json<EntryBody>, axum::extract::rejection::JsonRejection>,
) -> Result<(StatusCode, Json<catalog::Entry>), crate::Fail> {
    let Json(body) = body.map_err(|_| crate::Fail::bad("请填写名称与描述"))?;
    let db = state.db.lock().expect("db");
    let entry = catalog::create(&db.conn, catalog, &db.workspace_id, &body)?;
    Ok((StatusCode::CREATED, Json(entry)))
}

async fn update_catalog_entry(
    State(state): State<AppState>,
    Extension(catalog): Extension<Catalog>,
    AxumPath(id): AxumPath<String>,
    body: Result<Json<EntryBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<catalog::Entry>, crate::Fail> {
    let Json(body) = body.map_err(|_| crate::Fail::bad("请填写名称与描述"))?;
    let db = state.db.lock().expect("db");
    catalog::update(&db.conn, catalog, &db.workspace_id, &id, &body).map(Json)
}

async fn delete_catalog_entry(
    State(state): State<AppState>,
    Extension(catalog): Extension<Catalog>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode, crate::Fail> {
    let db = state.db.lock().expect("db");
    catalog::delete(&db.conn, catalog, &db.workspace_id, &id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct CalendarQuery {
    from: String,
    to: String,
}

async fn calendar(
    State(state): State<AppState>,
    AxumPath(project_id): AxumPath<String>,
    Query(query): Query<CalendarQuery>,
) -> Response {
    let db = state.db.lock().expect("db");
    if store::get_project(&db.conn, &db.workspace_id, &project_id)
        .ok()
        .flatten()
        .is_none()
    {
        return json_error(StatusCode::NOT_FOUND, "not_found", "项目不存在");
    }
    match store::list_calendar(&db.conn, &project_id, &query.from, &query.to) {
        Ok(tasks) => Json(json!({ "tasks": tasks })).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
struct JournalQuery {
    day: Option<String>,
}

async fn journal(State(state): State<AppState>, Query(query): Query<JournalQuery>) -> Response {
    let db = state.db.lock().expect("db");
    let workspace_id = db.workspace_id.clone();
    if let Some(day) = query.day {
        match (
            store::journal_by_day(&db.conn, &workspace_id, &day),
            store::journal_days(&db.conn, &workspace_id, 30),
        ) {
            (Ok(entries), Ok(days)) => Json(json!({ "day": day, "entries": entries, "days": days })).into_response(),
            (Err(err), _) | (_, Err(err)) => err.into_response(),
        }
    } else {
        match store::journal_recent(&db.conn, &workspace_id) {
            Ok((days, entries)) => {
                Json(json!({ "day": Value::Null, "entries": entries, "days": days })).into_response()
            }
            Err(err) => err.into_response(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JournalBody {
    body_md: String,
    entry_day: Option<String>,
}

async fn create_journal(
    State(state): State<AppState>,
    body: Result<Json<JournalBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    if body.body_md.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    }
    let day = body
        .entry_day
        .filter(|day| !day.is_empty())
        .unwrap_or_else(today_in_shanghai);
    let db = state.db.lock().expect("db");
    match store::create_journal(&db.conn, &db.workspace_id, body.body_md.trim(), &day) {
        Ok(entry) => (StatusCode::CREATED, Json(entry)).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn delete_journal(State(state): State<AppState>, AxumPath(entry_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    match store::delete_journal(&db.conn, &db.workspace_id, &entry_id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "not_found", "条目不存在"),
        Err(err) => err.into_response(),
    }
}

async fn list_progress(
    State(state): State<AppState>,
    AxumPath(task_id): AxumPath<String>,
) -> Response {
    let db = state.db.lock().expect("db");
    match store::list_progress(&db.conn, &task_id) {
        Ok(entries) => Json(json!({ "entries": entries })).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProgressBody {
    body_md: String,
    entry_day: Option<String>,
}

async fn create_progress(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
    AxumPath(task_id): AxumPath<String>,
    body: Result<Json<ProgressBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let trimmed = body.body_md.trim();
    if trimmed.is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "请填写工作进展");
    }
    if trimmed.chars().count() > 8000 {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "工作进展不能超过 8000 字");
    }
    let day = match body.entry_day.as_deref().map(str::trim).filter(|day| !day.is_empty()) {
        Some(raw) => {
            let parsed = calendar_day_in_shanghai(raw);
            if parsed.is_empty() {
                return json_error(StatusCode::BAD_REQUEST, "bad_request", "日期不合法");
            }
            parsed
        }
        None => today_in_shanghai(),
    };
    let db = state.db.lock().expect("db");
    match store::create_progress(&db.conn, &task_id, trimmed, &day, Some(&user.id)) {
        Ok(entry) => (StatusCode::CREATED, Json(entry)).into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Deserialize)]
struct ProgressIds {
    task_id: String,
    entry_id: String,
}

async fn delete_progress(
    State(state): State<AppState>,
    axum::Extension(CurrentUser(user)): axum::Extension<CurrentUser>,
    AxumPath(ids): AxumPath<ProgressIds>,
) -> Response {
    let db = state.db.lock().expect("db");
    match store::delete_progress(&db.conn, &ids.task_id, &ids.entry_id, Some(&user.id)) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => json_error(StatusCode::NOT_FOUND, "not_found", "条目不存在"),
        Err(err) => err.into_response(),
    }
}

async fn openapi_json() -> Response {
    let yaml: serde_yml::Value = match serde_yml::from_str(include_str!("../openapi.yaml")) {
        Ok(value) => value,
        Err(err) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, "internal", &err.to_string()),
    };
    match serde_json::to_value(yaml) {
        Ok(value) => Json(value).into_response(),
        Err(err) => json_error(StatusCode::INTERNAL_SERVER_ERROR, "internal", &err.to_string()),
    }
}

async fn docs() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        "<!doctype html><meta charset=\"utf-8\"><title>个人工作台 API</title><p>OpenAPI：<a href=\"/api/v1/openapi.json\">/api/v1/openapi.json</a></p>",
    )
}

async fn fallback(State(state): State<AppState>, req: Request) -> Response {
    let path = req.uri().path().to_string();
    if path.starts_with("/api") {
        return json_error(StatusCode::NOT_FOUND, "not_found", "不存在");
    }
    let Some(root) = state.web_dist.clone() else {
        return json_error(StatusCode::NOT_FOUND, "not_found", "不存在");
    };
    serve_static(&root, &path)
}

fn serve_static(root: &Path, pathname: &str) -> Response {
    let rel = if pathname == "/" { "/index.html" } else { pathname };
    let candidate = safe_join(root, rel);
    let use_index = candidate.as_ref().map(|path| !path.exists() || path.extension().is_none()).unwrap_or(true);
    let file = if use_index {
        root.join("index.html")
    } else {
        candidate.unwrap()
    };
    let Ok(bytes) = std::fs::read(&file) else {
        return json_error(StatusCode::NOT_FOUND, "not_found", "不存在");
    };
    let content_type = match file.extension().and_then(|ext| ext.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("json") => "application/json",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    };
    ([(header::CONTENT_TYPE, content_type)], bytes).into_response()
}

fn safe_join(root: &Path, rel: &str) -> Option<PathBuf> {
    let rel = rel.trim_start_matches('/');
    if rel.split('/').any(|part| part == "..") {
        return None;
    }
    Some(root.join(rel))
}

pub async fn serve(db: Db, web_dist: Option<PathBuf>, port: u16) -> Result<(), std::io::Error> {
    let app = router(db, web_dist);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    println!("服务监听 http://0.0.0.0:{port}");
    println!("健康检查 http://127.0.0.1:{port}/api/v1/health");
    println!("OpenAPI 文档 http://127.0.0.1:{port}/api/docs");
    axum::serve(listener, app).await
}

fn json_body(body: Result<Json<Value>, axum::extract::rejection::JsonRejection>) -> Result<Value, Response> {
    match body {
        Ok(Json(value)) => Ok(value),
        Err(_) => Err(json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误")),
    }
}

async fn list_drafts(State(state): State<AppState>) -> Response {
    let db = state.db.lock().expect("db");
    match crate::drafts::list(&db.conn, &db.workspace_id) {
        Ok(drafts) => Json(json!({ "drafts": drafts })).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn create_draft(
    State(state): State<AppState>,
    body: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(body) = json_body(body) else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match crate::drafts::create(&db.conn, &db.workspace_id, &body) {
        Ok(detail) => Json(detail).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn get_draft(State(state): State<AppState>, AxumPath(draft_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    match crate::drafts::detail(&db.conn, &db.workspace_id, &draft_id) {
        Ok(detail) => Json(detail).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn patch_draft(
    State(state): State<AppState>,
    AxumPath(draft_id): AxumPath<String>,
    body: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(body) = json_body(body) else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match crate::drafts::patch(&db.conn, &db.workspace_id, &draft_id, &body) {
        Ok(detail) => Json(detail).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn create_draft_item(
    State(state): State<AppState>,
    AxumPath(draft_id): AxumPath<String>,
    body: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(body) = json_body(body) else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match crate::drafts::create_item(&db.conn, &db.workspace_id, &draft_id, &body) {
        Ok(detail) => Json(detail).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn patch_draft_item(
    State(state): State<AppState>,
    AxumPath((draft_id, item_id)): AxumPath<(String, String)>,
    body: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(body) = json_body(body) else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match crate::drafts::patch_item(&db.conn, &db.workspace_id, &draft_id, &item_id, &body) {
        Ok(detail) => Json(detail).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn delete_draft_item(
    State(state): State<AppState>,
    AxumPath((draft_id, item_id)): AxumPath<(String, String)>,
) -> Response {
    let db = state.db.lock().expect("db");
    match crate::drafts::delete_item(&db.conn, &db.workspace_id, &draft_id, &item_id) {
        Ok(detail) => Json(detail).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn put_draft_labels(
    State(state): State<AppState>,
    AxumPath((draft_id, item_id)): AxumPath<(String, String)>,
    body: Result<Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Ok(body) = json_body(body) else {
        return json_error(StatusCode::BAD_REQUEST, "bad_request", "参数错误");
    };
    let db = state.db.lock().expect("db");
    match crate::drafts::set_labels(&db.conn, &db.workspace_id, &draft_id, &item_id, &body) {
        Ok(detail) => Json(detail).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn send_draft_message(
    State(state): State<AppState>,
    AxumPath(draft_id): AxumPath<String>,
    request: Request,
) -> Response {
    let parsed = parse_named_chat_send(request, &state, ChatTextField::Body).await;
    let (text, files, _) = match parsed {
        Ok(value) => value,
        Err(response) => return response,
    };
    let db = state.db.lock().expect("db");
    let dir = db.attachment_root.clone();
    match crate::drafts::send_with(&db.conn, &dir, &db.workspace_id, &draft_id, &text, &files) {
        Ok(detail) => Json(detail).into_response(),
        Err(err) => err.into_response(),
    }
}

async fn discard_draft(State(state): State<AppState>, AxumPath(draft_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    match crate::drafts::discard(&db.conn, &db.workspace_id, &draft_id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => err.into_response(),
    }
}

async fn promote_draft(State(state): State<AppState>, AxumPath(draft_id): AxumPath<String>) -> Response {
    let db = state.db.lock().expect("db");
    match crate::drafts::promote(&db.conn, &db.workspace_id, &draft_id) {
        Ok(task) => Json(task).into_response(),
        Err(err) => err.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use tower::ServiceExt;

    fn test_app() -> Router {
        let path = std::env::temp_dir().join(format!("goosefs-api-{}.sqlite", uuid::Uuid::new_v4()));
        let _ = std::fs::remove_file(&path);
        let mut db = crate::db::open(path.to_str().unwrap()).expect("open");
        let attach_base =
            std::env::temp_dir().join(format!("goosefs-http-attach-{}", uuid::Uuid::new_v4()));
        db.attachment_root = attach_base.join("chat-attachments");
        db.task_attachment_root = attach_base.join("task-attachments");
        router(db, None)
    }

    async fn body_json(response: Response) -> Value {
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    }

    #[tokio::test]
    async fn health_and_login_round_trip() {
        let app = test_app();
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let health = body_json(response).await;
        assert_eq!(health["status"], "ok");
        assert_eq!(health["product"], "个人工作台");

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/auth/login")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"account":"demo","password":"demo"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let session = body_json(response).await;
        let token = session["token"].as_str().unwrap().to_string();

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/projects")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let projects = body_json(response).await;
        assert!(projects["projects"].as_array().unwrap().len() >= 2);

        let denied = test_app()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/projects")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    }

    async fn login_token(app: &Router) -> String {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/auth/login")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"account":"demo","password":"demo"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        body_json(response).await["token"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[tokio::test]
    async fn catalogs_keep_separate_names_and_stable_ids() {
        let app = test_app();
        let skills = "/api/v1/skills";
        let mcp = "/api/v1/mcp-servers";
        for path in [skills, mcp] {
            let response = app.clone().oneshot(
                Request::builder().uri(path).body(Body::empty()).unwrap()
            ).await.unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }

        let token = login_token(&app).await;
        let request = |method: &str, path: &str, body: Value| {
            app.clone().oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
        };
        let blank = request("POST", skills, json!({ "name": "　 " })).await.unwrap();
        assert_eq!(blank.status(), StatusCode::BAD_REQUEST);
        let unsupported = request("POST", mcp, json!({ "name": "样例", "command": "sample" })).await.unwrap();
        assert_eq!(unsupported.status(), StatusCode::BAD_REQUEST);

        let mut ids = Vec::new();
        for path in [skills, mcp] {
            let created = request("POST", path, json!({ "name": " 同名 ", "description": "第一行\n第二行" }))
                .await.unwrap();
            assert_eq!(created.status(), StatusCode::CREATED);
            let entry = body_json(created).await;
            assert_eq!(entry["name"], "同名");
            assert_eq!(entry["description"], "第一行\n第二行");
            let id = entry["id"].as_str().unwrap();
            assert!(uuid::Uuid::parse_str(id).is_ok());
            ids.push(id.to_owned());

            let duplicate = request("POST", path, json!({ "name": "同名" })).await.unwrap();
            assert_eq!(body_json(duplicate).await["error"]["code"], "conflict");

            let item = format!("{path}/{id}");
            let updated = request("PUT", &item, json!({ "name": "已改名" })).await.unwrap();
            assert_eq!(updated.status(), StatusCode::OK);
            let updated = body_json(updated).await;
            assert_eq!(updated["id"], id);
            assert_eq!(updated["createdAt"], entry["createdAt"]);
            assert_eq!(updated["description"], "");
            assert_eq!(body_json(request("GET", &item, Value::Null).await.unwrap()).await, updated);
            assert_eq!(body_json(request("GET", path, Value::Null).await.unwrap()).await,
                json!({ "entries": [updated] }));
        }
        assert_ne!(ids[0], ids[1]);
        let wrong_kind = format!("{skills}/{}", ids[1]);
        let response = request("GET", &wrong_kind, Value::Null).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let response = request("DELETE", &wrong_kind, Value::Null).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        for (path, id) in [skills, mcp].into_iter().zip(ids) {
            let item = format!("{path}/{id}");
            let deleted = request("DELETE", &item, Value::Null).await.unwrap();
            assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
            let response = request("PUT", &item, json!({ "name": "无条目" })).await.unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            assert_eq!(body_json(request("GET", path, Value::Null).await.unwrap()).await,
                json!({ "entries": [] }));
        }
    }

    #[tokio::test]
    async fn new_classification_entries_require_descriptions_and_legacy_entries_can_be_edited() {
        let app = test_app();
        let token = login_token(&app).await;
        let request = |method: &str, path: &str, body: Value| {
            app.clone().oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
        };

        let projects = body_json(request("GET", "/api/v1/projects", Value::Null).await.unwrap()).await;
        let legacy = &projects["projects"][0];
        assert_eq!(legacy["description"], "");
        let project = format!("/api/v1/projects/{}", legacy["id"].as_str().unwrap());
        let board = body_json(request("GET", &format!("{project}/board"), Value::Null).await.unwrap()).await;
        let theme = &board["themes"][0];
        let label = &board["labels"][0];

        for (path, field) in [
            ("/api/v1/projects".to_string(), "项目描述"),
            (format!("{project}/themes"), "主题描述"),
            ("/api/v1/labels".to_string(), "标签描述"),
        ] {
            for body in [
                json!({ "name": "客户运维" }),
                json!({ "name": "客户运维", "description": "　 \n " }),
            ] {
                let rejected = request("POST", &path, body).await.unwrap();
                assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
                assert_eq!(body_json(rejected).await["error"]["message"], format!("请填写{field}"));
            }
            let created = request(
                "POST",
                &path,
                json!({ "name": "客户运维", "description": "  客户现网的技术运维  " }),
            ).await.unwrap();
            assert_eq!(created.status(), StatusCode::CREATED);
            assert_eq!(body_json(created).await["description"], "客户现网的技术运维");
        }

        for (path, patch) in [
            (project, json!({ "workPath": "/work/goosefs" })),
            (format!("/api/v1/themes/{}", theme["id"].as_str().unwrap()), json!({ "scenarios": "待归类" })),
            (format!("/api/v1/labels/{}", label["id"].as_str().unwrap()), json!({ "color": "#0ea5e9" })),
        ] {
            let updated = request("PATCH", &path, patch).await.unwrap();
            assert_eq!(updated.status(), StatusCode::OK);
            assert_eq!(body_json(updated).await["description"], "");
            let described = request("PATCH", &path, json!({ "description": "存量分类说明" })).await.unwrap();
            assert_eq!(described.status(), StatusCode::OK);
            assert_eq!(body_json(described).await["description"], "存量分类说明");
        }
    }

    #[tokio::test]
    async fn board_overdue_comment_and_delete() {
        let app = test_app();
        let token = login_token(&app).await;
        let auth = format!("Bearer {token}");
        let projects = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/projects")
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let alpha = projects["projects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|project| project["slug"] == "alpha")
            .unwrap();
        let project_id = alpha["id"].as_str().unwrap();
        let board = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/projects/{project_id}/board"))
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        assert!(board["columns"].as_array().unwrap().len() == 5);
        assert!(board["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|task| task["title"] == "梳理看板交互"));

        let overdue = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/tasks?overdue=true")
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let titles: Vec<_> = overdue["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|task| task["title"].as_str().unwrap())
            .collect();
        assert!(titles.contains(&"梳理看板交互"));

        let bad = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/projects/{project_id}/tasks"))
                    .header("authorization", &auth)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"title":"日期不对","startAt":"2026-12-10","dueAt":"2026-12-01"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
        assert_eq!(body_json(bad).await["error"]["message"], "到期日不能早于开始日期");

        let created = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/v1/projects/{project_id}/tasks"))
                        .header("authorization", &auth)
                        .header("content-type", "application/json")
                        .body(Body::from(r#"{"title":"契约任务","priority":"low"}"#))
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let task_id = created["id"].as_str().unwrap();
        let comment = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/v1/tasks/{task_id}/comments"))
                        .header("authorization", &auth)
                        .header("content-type", "application/json")
                        .body(Body::from(r#"{"bodyMd":"第一条"}"#))
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let comment_id = comment["id"].as_str().unwrap();
        let reply = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/tasks/{task_id}/comments"))
                    .header("authorization", &auth)
                    .header("content-type", "application/json")
                    .body(Body::from(format!(
                        r#"{{"bodyMd":"回复","parentId":"{comment_id}"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::CREATED);

        let removed = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/v1/tasks/{task_id}"))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(removed.status(), StatusCode::NO_CONTENT);
        let board_after = body_json(
            app.oneshot(
                Request::builder()
                    .uri(format!("/api/v1/projects/{project_id}/board"))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
        )
        .await;
        assert!(!board_after["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|task| task["id"] == task_id));
    }

    #[tokio::test]
    async fn squad_layer_mounts_round_trip() {
        let app = test_app();
        let token = login_token(&app).await;
        let request = |method: &str, path: &str, body: Value| {
            app.clone().oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
        };
        let empty = body_json(request("GET", "/api/v1/squad-layer/mounts", Value::Null).await.unwrap()).await;
        assert_eq!(empty["skills"].as_array().unwrap().len(), 0);
        assert_eq!(empty["mcpServers"].as_array().unwrap().len(), 0);

        let skill = body_json(
            request("POST", "/api/v1/skills", json!({ "name": "小队技能" }))
                .await
                .unwrap(),
        )
        .await;
        let skill_id = skill["id"].as_str().unwrap();
        let missing = request(
            "PUT",
            "/api/v1/squad-layer/mounts",
            json!({ "skillIds": [skill_id], "mcpServerIds": [] }),
        )
        .await
        .unwrap();
        assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
        assert!(body_json(missing).await["error"]["message"]
            .as_str()
            .unwrap()
            .contains("SKILL.md"));

        let saved_files = request(
            "PUT",
            &format!("/api/v1/skills/{skill_id}/files"),
            json!({ "files": [{ "path": "SKILL.md", "content": "共享正文" }] }),
        )
        .await
        .unwrap();
        assert_eq!(saved_files.status(), StatusCode::NO_CONTENT);

        let server = body_json(
            request("POST", "/api/v1/mcp-servers", json!({ "name": "小队 MCP" }))
                .await
                .unwrap(),
        )
        .await;
        let server_id = server["id"].as_str().unwrap();
        let configured = request(
            "PUT",
            &format!("/api/v1/mcp-servers/{server_id}/configuration"),
            json!({ "type": "stdio", "command": "/bin/goosefs-agent", "args": ["api-mcp"] }),
        )
        .await
        .unwrap();
        assert_eq!(configured.status(), StatusCode::OK);

        let saved = request(
            "PUT",
            "/api/v1/squad-layer/mounts",
            json!({ "skillIds": [skill_id], "mcpServerIds": [server_id] }),
        )
        .await
        .unwrap();
        assert_eq!(saved.status(), StatusCode::OK);
        let saved = body_json(saved).await;
        assert_eq!(saved["skills"][0]["id"], skill_id);
        assert_eq!(saved["mcpServers"][0]["name"], "小队 MCP");
        let loaded = body_json(request("GET", "/api/v1/squad-layer/mounts", Value::Null).await.unwrap()).await;
        assert_eq!(loaded, saved);
    }

    #[tokio::test]
    async fn execute_without_pm_runtime_is_rejected_in_chinese() {
        let app = test_app();
        let token = login_token(&app).await;
        let auth = format!("Bearer {token}");
        let projects = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/projects")
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let project_id = projects["projects"][0]["id"].as_str().unwrap();
        let created = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/v1/projects/{project_id}/tasks"))
                        .header("authorization", &auth)
                        .header("content-type", "application/json")
                        .body(Body::from(r#"{"title":"还不能执行"}"#))
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let task_id = created["id"].as_str().unwrap();
        let denied = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/tasks/{task_id}/execute"))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::BAD_REQUEST);
        assert_eq!(body_json(denied).await["error"]["message"], "先给 PM 指定运行时");
    }

    #[tokio::test]
    async fn human_cannot_recruit_or_remove_squad_members() {
        let app = test_app();
        let token = login_token(&app).await;
        let auth = format!("Bearer {token}");
        let agents = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/agents")
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let pm_id = agents["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|agent| agent["name"] == "PM")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let created = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/squads")
                        .header("authorization", &auth)
                        .header("content-type", "application/json")
                        .body(Body::from(format!(
                            r#"{{"name":"房间小队","description":"","pmAgentId":"{pm_id}"}}"#
                        )))
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let squad_id = created["id"].as_str().unwrap();
        let recruit = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/squads/{squad_id}/members"))
                    .header("authorization", &auth)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"agentId":"whoever"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(recruit.status(), StatusCode::BAD_REQUEST);
        assert_eq!(body_json(recruit).await["error"]["message"], "只有 PM 能拉人");
        let remove = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/v1/squads/{squad_id}/members/whoever"))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(remove.status(), StatusCode::BAD_REQUEST);
        assert_eq!(body_json(remove).await["error"]["message"], "只有 PM 能移出");
    }

    #[tokio::test]
    async fn task_progress_create_list_reject_delete_and_missing() {
        let app = test_app();
        let token = login_token(&app).await;
        let auth = format!("Bearer {token}");
        let request = |method: &str, path: &str, body: Option<Value>| {
            let mut builder = Request::builder()
                .method(method)
                .uri(path)
                .header("authorization", &auth);
            let payload = if let Some(body) = body {
                builder = builder.header("content-type", "application/json");
                Body::from(body.to_string())
            } else {
                Body::empty()
            };
            app.clone().oneshot(builder.body(payload).unwrap())
        };

        let projects = body_json(request("GET", "/api/v1/projects", None).await.unwrap()).await;
        let project_id = projects["projects"][0]["id"].as_str().unwrap();
        let created_task = body_json(
            request(
                "POST",
                &format!("/api/v1/projects/{project_id}/tasks"),
                Some(json!({ "title": "进展任务" })),
            )
            .await
            .unwrap(),
        )
        .await;
        let task_id = created_task["id"].as_str().unwrap().to_string();
        let progress_path = format!("/api/v1/tasks/{task_id}/progress");

        let empty = request("POST", &progress_path, Some(json!({ "bodyMd": "   \n" })))
            .await
            .unwrap();
        assert_eq!(empty.status(), StatusCode::BAD_REQUEST);
        assert_eq!(body_json(empty).await["error"]["message"], "请填写工作进展");

        let too_long = "进".repeat(8001);
        let rejected = request("POST", &progress_path, Some(json!({ "bodyMd": too_long })))
            .await
            .unwrap();
        assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            body_json(rejected).await["error"]["message"],
            "工作进展不能超过 8000 字"
        );

        let first = request(
            "POST",
            &progress_path,
            Some(json!({ "bodyMd": "  先做接口  ", "entryDay": "2026-12-20" })),
        )
        .await
        .unwrap();
        assert_eq!(first.status(), StatusCode::CREATED);
        let first = body_json(first).await;
        assert_eq!(first["taskId"], task_id);
        assert_eq!(first["entryDay"], "2026-12-20");
        assert_eq!(first["bodyMd"], "先做接口");
        assert_eq!(first["sortOrder"], 0);

        let second = body_json(
            request(
                "POST",
                &progress_path,
                Some(json!({ "bodyMd": "补上测试", "entryDay": "2026-12-20" })),
            )
            .await
            .unwrap(),
        )
        .await;
        assert_eq!(second["sortOrder"], 1);

        let later = body_json(
            request(
                "POST",
                &progress_path,
                Some(json!({ "bodyMd": "第二天继续", "entryDay": "2026-12-21" })),
            )
            .await
            .unwrap(),
        )
        .await;
        assert_eq!(later["entryDay"], "2026-12-21");

        let listed = body_json(request("GET", &progress_path, None).await.unwrap()).await;
        let entries = listed["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0]["bodyMd"], "先做接口");
        assert_eq!(entries[1]["bodyMd"], "补上测试");
        assert_eq!(entries[2]["bodyMd"], "第二天继续");
        assert_eq!(entries[0]["entryDay"], "2026-12-20");
        assert_eq!(entries[2]["entryDay"], "2026-12-21");

        let activities = body_json(
            request(
                "GET",
                &format!("/api/v1/tasks/{task_id}/activities?order=asc"),
                None,
            )
            .await
            .unwrap(),
        )
        .await;
        assert!(activities["activities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["field"] == "progress" && item["newValue"] == "先做接口"));

        let entry_id = first["id"].as_str().unwrap();
        let deleted = request(
            "DELETE",
            &format!("{progress_path}/{entry_id}"),
            None,
        )
        .await
        .unwrap();
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
        let after = body_json(request("GET", &progress_path, None).await.unwrap()).await;
        let remaining: Vec<_> = after["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect();
        assert!(!remaining.contains(&entry_id));
        assert_eq!(remaining.len(), 2);

        let missing_entry = request(
            "DELETE",
            &format!("{progress_path}/{entry_id}"),
            None,
        )
        .await
        .unwrap();
        assert_eq!(missing_entry.status(), StatusCode::NOT_FOUND);

        let missing_task = request("GET", "/api/v1/tasks/missing-task/progress", None)
            .await
            .unwrap();
        assert_eq!(missing_task.status(), StatusCode::NOT_FOUND);
        let missing_create = request(
            "POST",
            "/api/v1/tasks/missing-task/progress",
            Some(json!({ "bodyMd": "不该写入" })),
        )
        .await
        .unwrap();
        assert_eq!(missing_create.status(), StatusCode::NOT_FOUND);

        let removed_task = request("DELETE", &format!("/api/v1/tasks/{task_id}"), None)
            .await
            .unwrap();
        assert_eq!(removed_task.status(), StatusCode::NO_CONTENT);
        let gone = request("GET", &progress_path, None).await.unwrap();
        assert_eq!(gone.status(), StatusCode::NOT_FOUND);
    }

    fn multipart_file(field: &str, filename: &str, mime: &str, bytes: &[u8]) -> (String, Vec<u8>) {
        let boundary = "----goosefsbound";
        let mut body = Vec::new();
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\n")
                .as_bytes(),
        );
        body.extend_from_slice(format!("Content-Type: {mime}\r\n\r\n").as_bytes());
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        (format!("multipart/form-data; boundary={boundary}"), body)
    }

    async fn body_bytes(response: Response) -> Vec<u8> {
        to_bytes(response.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap()
            .to_vec()
    }

    #[tokio::test]
    async fn task_attachments_upload_list_public_and_delete() {
        let app = test_app();
        let token = login_token(&app).await;
        let auth = format!("Bearer {token}");
        let projects = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/projects")
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let project_id = projects["projects"][0]["id"].as_str().unwrap();
        let created = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/v1/projects/{project_id}/tasks"))
                        .header("authorization", &auth)
                        .header("content-type", "application/json")
                        .body(Body::from(r#"{"title":"带附件的工作项"}"#))
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let task_id = created["id"].as_str().unwrap().to_string();

        let missing = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/tasks/missing-task/attachments")
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);

        let (content_type, body) = multipart_file("file", "note.txt", "text/plain", b"hello attachment");
        let denied = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/tasks/{task_id}/attachments"))
                    .header("content-type", &content_type)
                    .body(Body::from(body.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);

        let uploaded = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/tasks/{task_id}/attachments"))
                    .header("authorization", &auth)
                    .header("content-type", &content_type)
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(uploaded.status(), StatusCode::CREATED);
        let uploaded = body_json(uploaded).await;
        let attachment_id = uploaded["attachments"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(uploaded["attachments"][0]["name"], "note.txt");
        assert_eq!(
            uploaded["attachments"][0]["publicUrl"],
            format!("/files/task-attachments/{attachment_id}")
        );

        let listed = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/tasks/{task_id}/attachments"))
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(listed["attachments"].as_array().unwrap().len(), 1);

        let public = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/files/task-attachments/{attachment_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(public.status(), StatusCode::OK);
        let disposition = public
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string();
        assert!(disposition.starts_with("attachment;"));
        assert!(disposition.contains("filename=\"note.txt\""));
        assert_eq!(body_bytes(public).await, b"hello attachment");

        let text = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/tasks/{task_id}/attachments/{attachment_id}"))
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(text["text"], "hello attachment");
        assert!(text.get("truncated").is_none());

        let png: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
            0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
            0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
            0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
            0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let (image_type, image_body) = multipart_file("files", "dot.png", "image/png", png);
        let image_uploaded = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/v1/tasks/{task_id}/attachments"))
                        .header("authorization", &auth)
                        .header("content-type", image_type)
                        .body(Body::from(image_body))
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let image_id = image_uploaded["attachments"][0]["id"].as_str().unwrap().to_string();
        let image_public = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/files/task-attachments/{image_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(image_public.status(), StatusCode::OK);
        let image_disposition = image_public
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string();
        assert!(image_disposition.starts_with("inline;"));
        assert!(image_disposition.contains("filename=\"dot.png\""));
        let image_detail = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/tasks/{task_id}/attachments/{image_id}"))
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(image_detail["mime"], "image/png");
        assert_eq!(image_detail["name"], "dot.png");
        assert!(image_detail.get("text").is_none());
        assert!(image_detail.get("data").is_none());
        assert!(image_detail.get("bytes").is_none());
        assert!(image_detail.get("content").is_none());

        let (bad_type, bad_body) = multipart_file("file", "run.exe", "application/octet-stream", b"MZ");
        let rejected_type = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/tasks/{task_id}/attachments"))
                    .header("authorization", &auth)
                    .header("content-type", bad_type)
                    .body(Body::from(bad_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rejected_type.status(), StatusCode::BAD_REQUEST);

        let (big_type, big_body) = multipart_file(
            "file",
            "big.txt",
            "text/plain",
            &vec![b'a'; crate::chat::MAX_ATTACHMENT_BYTES + 1],
        );
        let rejected_size = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/tasks/{task_id}/attachments"))
                    .header("authorization", &auth)
                    .header("content-type", big_type)
                    .body(Body::from(big_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rejected_size.status(), StatusCode::BAD_REQUEST);

        let deleted = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/v1/tasks/{task_id}/attachments/{attachment_id}"))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
        let gone = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/files/task-attachments/{attachment_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(gone.status(), StatusCode::NOT_FOUND);

        let removed_task = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/v1/tasks/{task_id}"))
                    .header("authorization", &auth)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(removed_task.status(), StatusCode::NO_CONTENT);
        let image_gone = app
            .oneshot(
                Request::builder()
                    .uri(format!("/files/task-attachments/{image_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(image_gone.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn voice_routes_require_login() {
        let app = test_app();
        for (method, path) in [
            ("GET", "/api/v1/voice/status"),
            ("POST", "/api/v1/voice/recognize"),
            ("POST", "/api/v1/voice/corrections"),
            ("GET", "/api/v1/voice/pending"),
            ("GET", "/api/v1/voice/hotwords"),
            ("POST", "/api/v1/voice/hotwords/commit"),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{method} {path}");
        }
    }

    #[tokio::test]
    async fn voice_pending_starts_empty_and_keeps_corrections() {
        let app = test_app();
        let token = login_token(&app).await;
        let status = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/voice/status")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(status.status(), StatusCode::OK);
        let status_json = body_json(status).await;
        assert_eq!(status_json["model"], "HY-ASR-3-Stream");
        assert_eq!(status_json["maxSeconds"], 60);
        assert!(status_json.get("token").is_none());
        assert!(status_json.get("configured").is_some());

        let pending = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/voice/pending")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pending.status(), StatusCode::OK);
        assert_eq!(body_json(pending).await["words"].as_array().unwrap().len(), 0);

        let recorded = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/voice/corrections")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"asrText":"打开混圆工作台","finalText":"打开混元工作台","surface":"chat"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(recorded.status(), StatusCode::OK);
        let added = body_json(recorded).await;
        assert_eq!(added["added"][0], "混元");

        let pending = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/voice/pending")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let words = body_json(pending).await;
        assert_eq!(words["words"][0]["word"], "混元");
        assert_eq!(words["words"][0]["sourceSurface"], "chat");
    }

    fn multipart_chat(
        text_field: &str,
        text: &str,
        files: &[(&str, &str, &[u8])],
    ) -> (String, Vec<u8>) {
        let boundary = "----goosefschatbound";
        let mut body = Vec::new();
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{text_field}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(text.as_bytes());
        body.extend_from_slice(b"\r\n");
        for (filename, mime, bytes) in files {
            body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
            body.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n")
                    .as_bytes(),
            );
            body.extend_from_slice(format!("Content-Type: {mime}\r\n\r\n").as_bytes());
            body.extend_from_slice(bytes);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        (format!("multipart/form-data; boundary={boundary}"), body)
    }

    async fn bring_runtime_online(app: &Router, token: &str) -> String {
        let daemon = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/daemon/login")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let daemon_token = daemon["token"].as_str().unwrap();
        let registered = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/daemon/register")
                    .header("authorization", format!("Bearer {daemon_token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"daemonId":"machine-1","deviceName":"本机","runtimes":[{"provider":"codebuddy","name":"codebuddy","version":"1"}]}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(registered.status(), StatusCode::OK);
        let runtimes = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/runtimes")
                        .header("authorization", format!("Bearer {token}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        runtimes["runtimes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|runtime| runtime["provider"] == "codebuddy")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    async fn agent_id_named(app: &Router, token: &str, name: &str) -> String {
        let agents = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/agents")
                        .header("authorization", format!("Bearer {token}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        agents["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|agent| agent["name"] == name)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    async fn patch_agent_runtime(app: &Router, token: &str, agent_id: &str, runtime_id: &str) {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/v1/agents/{agent_id}"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(format!(r#"{{"runtimeId":"{runtime_id}"}}"#)))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn draft_project_squad_multipart_attachments_round_trip() {
        let app = test_app();
        let token = login_token(&app).await;
        let auth = format!("Bearer {token}");
        let runtime_id = bring_runtime_online(&app, &token).await;
        let draft_agent = agent_id_named(&app, &token, "工作项草稿").await;
        patch_agent_runtime(&app, &token, &draft_agent, &runtime_id).await;
        let pm_id = agent_id_named(&app, &token, "PM").await;
        patch_agent_runtime(&app, &token, &pm_id, &runtime_id).await;

        let projects = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/projects")
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let project_id = projects["projects"][0]["id"].as_str().unwrap().to_string();
        let coder = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/agents")
                        .header("authorization", &auth)
                        .header("content-type", "application/json")
                        .body(Body::from(format!(
                            r#"{{"name":"编码","runtimeId":"{runtime_id}","description":"看这个目录。"}}"#
                        )))
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let coder_id = coder["id"].as_str().unwrap().to_string();
        let patched = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/v1/projects/{project_id}"))
                    .header("authorization", &auth)
                    .header("content-type", "application/json")
                    .body(Body::from(format!(
                        r#"{{"agentId":"{coder_id}","workPath":"/tmp"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(patched.status(), StatusCode::OK);

        let draft = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/drafts")
                        .header("authorization", &auth)
                        .header("content-type", "application/json")
                        .body(Body::from(format!(
                            r#"{{"projectId":"{project_id}","title":"贴图草稿"}}"#
                        )))
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let draft_id = draft["draft"]["id"].as_str().unwrap().to_string();

        let squad = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/squads")
                        .header("authorization", &auth)
                        .header("content-type", "application/json")
                        .body(Body::from(format!(
                            r#"{{"name":"贴图小队","description":"","pmAgentId":"{pm_id}"}}"#
                        )))
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let squad_id = squad["id"].as_str().unwrap().to_string();

        let png: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
            0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
            0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
            0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
            0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];

        for path in [
            format!("/api/v1/drafts/{draft_id}/messages"),
            format!("/api/v1/projects/{project_id}/chat/messages"),
            format!("/api/v1/squads/{squad_id}/chat/messages"),
        ] {
            let denied = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(&path)
                        .header("content-type", "application/json")
                        .body(Body::from(r#"{"body":"未登录","content":"未登录"}"#))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(denied.status(), StatusCode::UNAUTHORIZED, "{path}");
        }

        let (draft_type, draft_body) = multipart_chat("body", "看这张图", &[("截图.png", "image/png", png)]);
        let draft_sent = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/drafts/{draft_id}/messages"))
                    .header("authorization", &auth)
                    .header("content-type", draft_type)
                    .body(Body::from(draft_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(draft_sent.status(), StatusCode::OK);
        let draft_sent = body_json(draft_sent).await;
        let draft_attachment = draft_sent["chat"]["messages"][0]["attachments"][0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(draft_sent["chat"]["messages"][0]["attachments"][0]["name"], "截图.png");
        let draft_listed = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/drafts/{draft_id}"))
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(
            draft_listed["chat"]["messages"][0]["attachments"][0]["id"],
            draft_attachment
        );

        let (project_type, project_body) =
            multipart_chat("content", "项目截图", &[("shot.png", "image/png", png)]);
        let project_sent = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/projects/{project_id}/chat/messages"))
                    .header("authorization", &auth)
                    .header("content-type", project_type)
                    .body(Body::from(project_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(project_sent.status(), StatusCode::OK);
        let project_sent = body_json(project_sent).await;
        let project_attachment = project_sent["chat"]["messages"][0]["attachments"][0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let project_listed = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/projects/{project_id}/chat"))
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(
            project_listed["chat"]["messages"][0]["attachments"][0]["id"],
            project_attachment
        );

        let (squad_type, squad_body) =
            multipart_chat("content", "小队截图", &[("room.png", "image/png", png)]);
        let squad_sent = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/squads/{squad_id}/chat/messages"))
                    .header("authorization", &auth)
                    .header("content-type", squad_type)
                    .body(Body::from(squad_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(squad_sent.status(), StatusCode::OK);
        let squad_sent = body_json(squad_sent).await;
        let squad_attachment = squad_sent["chat"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|message| message["role"] == "user")
            .unwrap()["attachments"][0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        let squad_listed = body_json(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/squads/{squad_id}/chat"))
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let listed_user = squad_listed["chat"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|message| message["role"] == "user")
            .unwrap();
        assert_eq!(listed_user["attachments"][0]["id"], squad_attachment);
        assert_eq!(
            squad_listed["messages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|message| message["authorKind"] == "human")
                .unwrap()["attachments"][0]["id"],
            squad_attachment
        );

        for attachment_id in [&draft_attachment, &project_attachment, &squad_attachment] {
            let downloaded = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/chat/attachments/{attachment_id}"))
                        .header("authorization", &auth)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(downloaded.status(), StatusCode::OK);
            assert_eq!(body_bytes(downloaded).await, png);
        }

        let json_draft = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/drafts/{draft_id}/messages"))
                    .header("authorization", &auth)
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"body":"只发文字"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(json_draft.status(), StatusCode::OK);

        let too_many: Vec<(&str, &str, &[u8])> = (0..6)
            .map(|_| ("a.txt", "text/plain", b"hello" as &[u8]))
            .collect();
        let (many_type, many_body) = multipart_chat("content", "太多", &too_many);
        let rejected_many = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/projects/{project_id}/chat/messages"))
                    .header("authorization", &auth)
                    .header("content-type", many_type)
                    .body(Body::from(many_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rejected_many.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            body_json(rejected_many).await["error"]["message"],
            "一轮最多 5 个附件"
        );

        let (bad_type, bad_body) = multipart_chat("body", "坏类型", &[("run.exe", "application/octet-stream", b"MZ")]);
        let rejected_type = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/drafts/{draft_id}/messages"))
                    .header("authorization", &auth)
                    .header("content-type", bad_type)
                    .body(Body::from(bad_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rejected_type.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            body_json(rejected_type).await["error"]["message"],
            "不支持的附件类型"
        );

        let (squad_bad_type, squad_bad_body) =
            multipart_chat("content", "坏类型", &[("run.exe", "application/octet-stream", b"MZ")]);
        let squad_rejected = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/squads/{squad_id}/chat/messages"))
                    .header("authorization", &auth)
                    .header("content-type", squad_bad_type)
                    .body(Body::from(squad_bad_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(squad_rejected.status(), StatusCode::BAD_REQUEST);
    }
}
