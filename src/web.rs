use std::{collections::HashMap, net::SocketAddr, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use axum::{
    Extension, Form, Json, Router,
    extract::{
        DefaultBodyLimit, Multipart, Path, Query, Request, State, multipart::MultipartError,
    },
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use grammers_session::types::PeerId;
use hermes_tdata::TDesktop;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio_postgres::{Client, Row};
use tower_http::services::ServeDir;

use crate::{
    delivery_log,
    group_link::{GroupAccess, GroupLink, group_access},
    session::{
        ACCOUNT_PROFILE_END, ACCOUNT_PROFILE_PREFIX, SharedSession, account_profile, import_account,
    },
    telegram::{account_user, send_chat_message},
    worker::{Schedule, WorkerStatus, Workers},
};

const ADDRESS: &str = "127.0.0.1:8080";
const ORIGIN: &str = "http://127.0.0.1:8080";
const UPLOAD_LIMIT: usize = 8 * 1024 * 1024;
const INVALID_CHAT: &str = "Введи отрицательный ID группы или положительный ID пользователя Telegram. Пустое поле снимает привязку.";

type ApiError = (StatusCode, &'static str);

pub async fn run_web_panel(db: Client, api_id: i32, listen: SocketAddr) -> Result<()> {
    let index: Arc<str> = tokio::fs::read_to_string("frontend/dist/index.html")
        .await
        .context("run npm --prefix frontend ci and npm --prefix frontend run build from the project root")?
        .into();
    let listener = TcpListener::bind(listen)
        .await
        .context("binding web panel")?;
    println!("Web panel: {ORIGIN}");
    axum::serve(
        listener,
        Router::new()
            .route("/", get(move || async move { Html(index.to_string()) }))
            .nest_service("/assets", ServeDir::new("frontend/dist/assets"))
            .route("/api/workers", get(list_workers))
            .route("/api/worker-statuses", get(worker_statuses))
            .route(
                "/api/workers/{id}/start",
                post(start_worker).layer(DefaultBodyLimit::max(64 * 1024)),
            )
            .route("/api/workers/{id}/stop", post(stop_worker))
            .route("/api/workers/{id}/delete", post(delete_worker))
            .route("/api/workers/{id}", get(worker_details))
            .route("/api/workers/{id}/logs", get(worker_logs))
            .route(
                "/api/workers/{id}/settings",
                post(save).layer(DefaultBodyLimit::max(64 * 1024)),
            )
            .route("/api/workers/{id}/profile", post(refresh_profile))
            .route(
                "/api/workers/{id}/group-link",
                post(check_group_link).layer(DefaultBodyLimit::max(2048)),
            )
            .route(
                "/api/workers/{id}/send",
                post(send_now).layer(DefaultBodyLimit::max(64 * 1024)),
            )
            .route(
                "/api/workers/import",
                post(upload).layer(DefaultBodyLimit::max(UPLOAD_LIMIT)),
            )
            .layer(Extension(api_id))
            .layer(Extension(Arc::new(Workers::default())))
            .layer(middleware::from_fn(local_request))
            .with_state(Arc::new(db)),
    )
    .await?;
    Ok(())
}

async fn local_request(request: Request, next: Next) -> Response {
    let headers = request.headers();
    if headers.get(header::HOST).and_then(|v| v.to_str().ok()) != Some(ADDRESS)
        || (request.method() == Method::POST
            && headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) != Some(ORIGIN))
    {
        return (
            StatusCode::FORBIDDEN,
            "Открой локальную панель, чтобы внести изменения.",
        )
            .into_response();
    }
    let cache = if request.uri().path().starts_with("/assets/") {
        "public, max-age=86400"
    } else {
        "no-store"
    };
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(
        "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
    ));
    response
}

async fn list_workers(State(db): State<Arc<Client>>) -> Result<Json<Vec<String>>, ApiError> {
    let rows = db
        .query(
            include_str!("../sql/workers/list.sql"),
            &[&ACCOUNT_PROFILE_PREFIX.as_bytes(), &ACCOUNT_PROFILE_END],
        )
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить список воркеров.",
            )
        })?;
    Ok(Json(
        rows.iter()
            .filter_map(|row| {
                let profile: &[u8] = row.get(0);
                let id =
                    std::str::from_utf8(profile.strip_prefix(ACCOUNT_PROFILE_PREFIX.as_bytes())?)
                        .ok()?;
                id.parse::<i64>().ok().map(|id| id.to_string())
            })
            .collect(),
    ))
}

async fn worker_statuses(
    Extension(workers): Extension<Arc<Workers>>,
) -> Json<HashMap<i64, WorkerStatus>> {
    Json(workers.statuses())
}

#[derive(Deserialize)]
struct LogCursor {
    before: Option<i64>,
}

async fn worker_logs(
    State(db): State<Arc<Client>>,
    Path(id): Path<i64>,
    Query(cursor): Query<LogCursor>,
) -> Result<Json<delivery_log::Page>, ApiError> {
    let profile = account_profile(id);
    delivery_log::list(&db, profile.as_bytes(), cursor.before)
        .await
        .map(Json)
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить журнал отправок.",
            )
        })
}

#[derive(Serialize)]
struct Profile {
    name: String,
    first_name: Option<String>,
    last_name: Option<String>,
    username: Option<String>,
    phone: Option<String>,
}

#[derive(Serialize)]
struct WorkerDetails {
    group_id: Option<String>,
    message_text: String,
    interval_minutes: Option<i32>,
    interval_unit: i32,
    send_immediately: bool,
    group_status: Option<GroupStatus>,
    profile: Option<Profile>,
}

async fn worker_details(
    State(db): State<Arc<Client>>,
    Path(id): Path<i64>,
) -> Result<Json<WorkerDetails>, ApiError> {
    let profile = account_profile(id);
    let row = db
        .query_opt(
            include_str!("../sql/workers/details.sql"),
            &[&profile.as_bytes()],
        )
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить настройки.",
            )
        })?
        .ok_or((StatusCode::NOT_FOUND, "Аккаунт не найден."))?;
    let name: Option<String> = row.get(2);
    let group_state: Option<String> = row.get(9);
    Ok(Json(WorkerDetails {
        group_id: row.get::<_, Option<i64>>(0).map(|id| id.to_string()),
        message_text: row.get(1),
        interval_minutes: row.get(7),
        interval_unit: row.get(8),
        send_immediately: row.get(11),
        group_status: group_state.map(|state| GroupStatus {
            state,
            error: row.get(10),
        }),
        profile: name.map(|name| Profile {
            name,
            first_name: row.get(5),
            last_name: row.get(6),
            username: row.get(3),
            phone: row.get(4),
        }),
    }))
}

#[derive(Deserialize)]
struct AccountForm {
    group_id: String,
    message_text: String,
    interval_minutes: Option<String>,
    interval_value: Option<String>,
    interval_unit: Option<i32>,
    send_immediately: Option<bool>,
}

async fn save(
    State(db): State<Arc<Client>>,
    Extension(workers): Extension<Arc<Workers>>,
    Path(id): Path<i64>,
    Form(form): Form<AccountForm>,
) -> Result<StatusCode, ApiError> {
    let chat = parse_chat_id(&form.group_id).ok_or((StatusCode::BAD_REQUEST, INVALID_CHAT))?;
    let text = form.message_text.replace("\r\n", "\n");
    if !valid_message(&text) {
        return Err((
            StatusCode::BAD_REQUEST,
            "Текст должен занимать не более 4096 единиц UTF-16 и не содержать нулевых символов.",
        ));
    }
    let (interval_value, unit) = match form.interval_value.as_deref() {
        Some(value) => (Some(value), form.interval_unit.unwrap_or(1)),
        None => (form.interval_minutes.as_deref(), 1),
    };
    let interval = parse_interval(interval_value.unwrap_or_default(), unit).ok_or((
        StatusCode::BAD_REQUEST,
        "Интервал должен быть положительным целым числом и не превышать 2147483647 минут после пересчёта.",
    ))?;
    let profile = account_profile(id);
    let row = db
        .query_opt(
            include_str!("../sql/workers/save_settings.sql"),
            &[
                &profile.as_bytes(),
                &chat,
                &text,
                &interval,
                &unit,
                &interval_value.is_some(),
                &form.send_immediately,
            ],
        )
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось сохранить настройки.",
            )
        })?
        .ok_or((StatusCode::NOT_FOUND, "Аккаунт не найден."))?;
    workers.configure(id, Delivery::from(row).into_schedule());
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct SendForm {
    group_id: i64,
    message_text: String,
}

#[derive(Serialize)]
struct SentMessage {
    message_id: i32,
}

async fn send_now(
    State(db): State<Arc<Client>>,
    Extension(api_id): Extension<i32>,
    Extension(workers): Extension<Arc<Workers>>,
    Path(id): Path<i64>,
    Form(form): Form<SendForm>,
) -> Response {
    let _permit = match workers.sending.try_acquire() {
        Ok(permit) => permit,
        Err(_) => {
            return (StatusCode::CONFLICT, "Другая отправка ещё не завершилась.").into_response();
        }
    };
    let delivery = match load_delivery(&db, id).await {
        Ok(delivery) => delivery,
        Err(error) => return error.into_response(),
    };
    if let Err(error) = check_message_to_send(delivery.chat, &delivery.text, &form) {
        return error.into_response();
    }
    let profile = account_profile(id);
    match delivery_log::record(
        &db,
        profile.as_bytes(),
        form.group_id,
        false,
        dispatch(Arc::clone(&db), api_id, id, form.group_id, &delivery.text),
    )
    .await
    {
        Ok(message_id) => Json(SentMessage { message_id }).into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error.to_string()).into_response(),
    }
}

fn check_message_to_send(chat: Option<i64>, text: &str, form: &SendForm) -> Result<(), ApiError> {
    if !chat.is_some_and(valid_chat_id) || text.trim().is_empty() || !valid_message(text) {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "Сохрани ID чата и непустой текст перед отправкой.",
        ));
    }
    if chat != Some(form.group_id) || text != form.message_text {
        return Err((
            StatusCode::CONFLICT,
            "Получатель или текст изменились. Обнови страницу перед отправкой.",
        ));
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
struct Delivery {
    #[serde(rename = "group_id")]
    chat: Option<i64>,
    #[serde(rename = "message_text")]
    text: String,
    interval_minutes: Option<i32>,
    #[serde(default)]
    send_immediately: bool,
}

impl From<Row> for Delivery {
    fn from(row: Row) -> Self {
        Self {
            chat: row.get(0),
            text: row.get(1),
            interval_minutes: row.get(2),
            send_immediately: row.get(3),
        }
    }
}

impl Delivery {
    fn into_schedule(self) -> Option<Schedule> {
        let chat = self.chat.filter(|id| valid_chat_id(*id))?;
        let minutes = self.interval_minutes.filter(|minutes| *minutes > 0)? as u64;
        if self.text.trim().is_empty() || !valid_message(&self.text) {
            return None;
        }
        Some(Schedule {
            chat,
            text: self.text,
            delay: Duration::from_secs(minutes * 60),
        })
    }
}

async fn load_delivery(db: &Client, id: i64) -> Result<Delivery, ApiError> {
    let profile = account_profile(id);
    let row = db
        .query_opt(
            include_str!("../sql/workers/message_to_send.sql"),
            &[&profile.as_bytes()],
        )
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить параметры отправки.",
            )
        })?
        .ok_or((StatusCode::NOT_FOUND, "Аккаунт не найден."))?;
    Ok(row.into())
}

async fn dispatch(
    db: Arc<Client>,
    api_id: i32,
    id: i64,
    chat: i64,
    text: &str,
) -> anyhow::Result<i32> {
    let session = SharedSession::open_account_on(db, id)
        .await
        .context("Не удалось открыть сессию воркера.")?;
    send_chat_message(session, api_id, id, chat, text).await
}

async fn start_worker(
    State(db): State<Arc<Client>>,
    Extension(api_id): Extension<i32>,
    Extension(workers): Extension<Arc<Workers>>,
    Path(id): Path<i64>,
    Form(confirmed): Form<Delivery>,
) -> Result<Json<WorkerStatus>, ApiError> {
    // shortcut: serialization with deletion uses the global send gate; split by worker if contention matters.
    let _permit = workers.sending.try_acquire().map_err(|_| WORKER_BUSY)?;
    let delivery = load_delivery(&db, id).await?;
    if delivery != confirmed {
        return Err((
            StatusCode::CONFLICT,
            "Настройки изменились. Обнови страницу перед запуском.",
        ));
    }
    let send_immediately = delivery.send_immediately;
    let status = workers
        .start(
            id,
            delivery.into_schedule(),
            send_immediately,
            move |schedule| {
                let db = Arc::clone(&db);
                async move {
                    let profile = account_profile(id);
                    delivery_log::record(&db, profile.as_bytes(), schedule.chat, true, async {
                    let current = load_delivery(&db, id)
                        .await
                        .map_err(|(_, message)| anyhow::anyhow!(message))?;
                    anyhow::ensure!(
                        current.into_schedule().as_ref() == Some(&schedule),
                        "Настройки изменились перед отправкой. Проверь их перед повторным запуском."
                    );
                    dispatch(Arc::clone(&db), api_id, id, schedule.chat, &schedule.text).await
                })
                .await
                .map(|_| ())
                .map_err(|error| error.to_string())
                }
            },
        )
        .ok_or((
            StatusCode::CONFLICT,
            "Воркер уже запущен или ещё останавливается.",
        ))?;
    Ok(Json(status))
}

async fn stop_worker(
    Extension(workers): Extension<Arc<Workers>>,
    Path(id): Path<i64>,
) -> StatusCode {
    workers.stop(id);
    StatusCode::NO_CONTENT
}

const WORKER_BUSY: ApiError = (
    StatusCode::CONFLICT,
    "Дождись завершения текущей операции и попробуй снова.",
);

async fn delete_worker(
    State(db): State<Arc<Client>>,
    Extension(workers): Extension<Arc<Workers>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let _permit = workers.sending.try_acquire().map_err(|_| WORKER_BUSY)?;
    let profile = account_profile(id);
    let changed = db
        .execute(
            include_str!("../sql/workers/delete.sql"),
            &[&profile.as_bytes()],
        )
        .await
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось удалить воркера.",
            )
        })?;
    if changed == 0 {
        return Err((StatusCode::NOT_FOUND, "Аккаунт не найден."));
    }
    workers.forget(id);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct GroupLinkForm {
    link: String,
    #[serde(default)]
    join: bool,
}

#[derive(Serialize)]
struct GroupStatus {
    state: String,
    error: Option<String>,
}

#[derive(Serialize)]
struct GroupLinkResponse {
    access: Option<GroupAccess>,
    status: GroupStatus,
}

fn group_link_state(access: &GroupAccess) -> &'static str {
    match access {
        GroupAccess::Member { .. } => "ok",
        GroupAccess::CanJoin {
            approval_required: true,
            ..
        } => "approval_required",
        GroupAccess::CanJoin { .. } => "not_member",
        GroupAccess::Pending => "pending",
    }
}

async fn check_group_link(
    State(db): State<Arc<Client>>,
    Extension(api_id): Extension<i32>,
    Extension(workers): Extension<Arc<Workers>>,
    Path(id): Path<i64>,
    Form(form): Form<GroupLinkForm>,
) -> Response {
    let Some(link) = GroupLink::parse(&form.link) else {
        return (
            StatusCode::BAD_REQUEST,
            "Вставь ссылку t.me/имя_группы или t.me/+приглашение.",
        )
            .into_response();
    };
    let Ok(_permit) = workers.sending.try_acquire() else {
        return (
            StatusCode::CONFLICT,
            "Дождись завершения текущего действия воркера и повтори проверку.",
        )
            .into_response();
    };
    let access = match SharedSession::open_account_on(Arc::clone(&db), id).await {
        Ok(session) => group_access(session, api_id, id, link, form.join).await,
        Err(_) => Err(anyhow::anyhow!("Не удалось открыть сессию воркера.")),
    };
    let (access, state, error) = match access {
        Ok(access) => {
            let state = group_link_state(&access);
            (Some(access), state, None)
        }
        Err(error) => (None, "error", Some(error.to_string())),
    };
    let profile = account_profile(id);
    match db
        .query_opt(
            include_str!("../sql/workers/save_group_access.sql"),
            &[&profile.as_bytes(), &state, &error],
        )
        .await
    {
        Ok(Some(row)) => Json(GroupLinkResponse {
            access,
            status: GroupStatus {
                state: row.get(0),
                error: row.get(1),
            },
        })
        .into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "Аккаунт не найден.").into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Не удалось сохранить статус группы. Проверь ссылку ещё раз.",
        )
            .into_response(),
    }
}

async fn refresh_profile(
    State(db): State<Arc<Client>>,
    Extension(api_id): Extension<i32>,
    Path(id): Path<i64>,
) -> Result<Json<Profile>, ApiError> {
    let session = SharedSession::open_account_on(Arc::clone(&db), id)
        .await
        .map_err(|_| (StatusCode::NOT_FOUND, "Не удалось открыть сессию воркера."))?;
    let user = account_user(session, api_id, id).await.map_err(|_| {
        (
            StatusCode::BAD_GATEWAY,
            "Telegram не вернул профиль. Проверь подключение и актуальность сессии.",
        )
    })?;
    let first_name = user.first_name().unwrap_or_default().trim();
    let last_name = user.last_name().unwrap_or_default().trim();
    let profile = Profile {
        name: format!("{first_name} {last_name}").trim().to_owned(),
        first_name: Some(first_name.to_owned()),
        last_name: Some(last_name.to_owned()),
        username: user.username().map(str::to_owned),
        phone: user.phone().map(str::to_owned),
    };
    let key = account_profile(id);
    db.execute(
        include_str!("../sql/workers/save_profile.sql"),
        &[
            &key.as_bytes(),
            &profile.name,
            &profile.username,
            &profile.phone,
            &profile.first_name,
            &profile.last_name,
        ],
    )
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Не удалось сохранить профиль.",
        )
    })?;
    Ok(Json(profile))
}

#[derive(Serialize)]
struct ImportResult {
    id: String,
    imported: bool,
}

async fn upload(
    State(db): State<Arc<Client>>,
    Extension(workers): Extension<Arc<Workers>>,
    mut files: Multipart,
) -> Result<Json<ImportResult>, ApiError> {
    let io_error = (
        StatusCode::INTERNAL_SERVER_ERROR,
        "Не удалось обработать загрузку.",
    );
    let invalid = (
        StatusCode::BAD_REQUEST,
        "Не удалось открыть tdata. Выбери папку Telegram Desktop без локального пароля.",
    );
    let temp = tempfile::tempdir().map_err(|_| io_error)?;
    while let Some(field) = files.next_field().await.map_err(upload_error)? {
        if field.name() != Some("tdata") {
            continue;
        }
        let Some(name) = field
            .file_name()
            .and_then(tdata_filename)
            .map(str::to_owned)
        else {
            continue;
        };
        let data = field.bytes().await.map_err(upload_error)?;
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(temp.path().join(name))
            .await
            .map_err(|err| {
                if err.kind() == std::io::ErrorKind::AlreadyExists {
                    invalid
                } else {
                    io_error
                }
            })?;
        use tokio::io::AsyncWriteExt;
        file.write_all(&data).await.map_err(|_| io_error)?;
        file.flush().await.map_err(|_| io_error)?;
    }
    let desktop = tokio::task::spawn_blocking(move || TDesktop::from_path(temp.path()))
        .await
        .map_err(|_| invalid)?
        .map_err(|_| invalid)?;
    let account = desktop.main_account().ok_or(invalid)?;
    let id = account.user_id();
    if PeerId::user(id).is_none() {
        return Err(invalid);
    }
    let _permit = workers.sending.try_acquire().map_err(|_| WORKER_BUSY)?;
    let imported = import_account(db.as_ref(), account, true)
        .await
        .map_err(|_| io_error)?
        == 1;
    Ok(Json(ImportResult {
        id: id.to_string(),
        imported,
    }))
}

fn upload_error(err: MultipartError) -> ApiError {
    (
        err.status(),
        "Не удалось принять файлы. Лимит загрузки — 8 МБ.",
    )
}

fn tdata_filename(path: &str) -> Option<&str> {
    // The parser reads key and account files from the root, never the nested cache.
    let name = path.strip_prefix("tdata/").unwrap_or(path);
    let base = name.strip_suffix('s').unwrap_or(name);
    (base == "key_data" || (base.len() == 16 && base.bytes().all(|c| c.is_ascii_hexdigit())))
        .then_some(name)
}

fn valid_message(text: &str) -> bool {
    !text.contains('\0') && text.encode_utf16().count() <= 4096
}

fn parse_interval(value: &str, unit: i32) -> Option<Option<i32>> {
    if !matches!(unit, 1 | 60 | 1440) {
        return None;
    }
    let value = value.trim();
    if value.is_empty() {
        return Some(None);
    }
    value
        .parse::<i32>()
        .ok()
        .filter(|amount| *amount > 0)
        .and_then(|amount| amount.checked_mul(unit))
        .map(Some)
}

fn parse_chat_id(value: &str) -> Option<Option<i64>> {
    let value = value.trim();
    if value.is_empty() {
        return Some(None);
    }
    let id: i64 = value.parse().ok()?;
    valid_chat_id(id).then_some(Some(id))
}

fn valid_chat_id(id: i64) -> bool {
    PeerId::from_bot_api_dialog_id(id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_only_accepts_root_session_files() {
        assert_eq!(tdata_filename("key_data"), Some("key_data"));
        assert_eq!(tdata_filename("tdata/key_datas"), Some("key_datas"));
        assert_eq!(
            tdata_filename("tdata/D877F783D5D3EF8Cs"),
            Some("D877F783D5D3EF8Cs")
        );
        for path in [
            "../key_data",
            "tdata/../key_datas",
            "tdata/cache/key_datas",
            "/key_data",
            r"tdata\key_data",
            "tdata/settingss",
        ] {
            assert_eq!(tdata_filename(path), None);
        }
    }

    #[test]
    fn enforces_telegram_message_length() {
        assert!(valid_message(&"😀".repeat(2048)));
        assert!(!valid_message(&"😀".repeat(2049)));
        assert!(!valid_message("a\0b"));
    }

    #[test]
    fn interval_converts_each_unit_to_minutes() {
        assert_eq!(parse_interval("  ", 1440), Some(None));
        assert_eq!(parse_interval(" 30 ", 1), Some(Some(30)));
        assert_eq!(parse_interval("2", 60), Some(Some(120)));
        assert_eq!(parse_interval("2", 1440), Some(Some(2880)));
        assert_eq!(parse_interval("1", 30), None);
        assert_eq!(parse_interval("2147483647", 60), None);
        for invalid in ["0", "-1", "1.5", "1e3", "2147483648", "час"] {
            assert_eq!(parse_interval(invalid, 1), None);
        }
    }

    #[test]
    fn sends_only_current_saved_group_and_message() {
        let form = SendForm {
            group_id: -42,
            message_text: "test".into(),
        };
        assert!(check_message_to_send(Some(-42), "test", &form).is_ok());
        assert_eq!(
            check_message_to_send(None, "test", &form).unwrap_err().0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            check_message_to_send(Some(-42), "  ", &form).unwrap_err().0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            check_message_to_send(Some(-43), "test", &form)
                .unwrap_err()
                .0,
            StatusCode::CONFLICT
        );
        assert_eq!(
            check_message_to_send(Some(-42), "changed", &form)
                .unwrap_err()
                .0,
            StatusCode::CONFLICT
        );
    }

    #[test]
    fn group_status_distinguishes_approval_from_a_sent_request() {
        assert_eq!(
            group_link_state(&GroupAccess::CanJoin {
                title: "Test".into(),
                approval_required: true
            }),
            "approval_required"
        );
        assert_eq!(group_link_state(&GroupAccess::Pending), "pending");
        assert_eq!(
            group_link_state(&GroupAccess::Member {
                title: "Test".into(),
                chat_id: "-42".into()
            }),
            "ok"
        );
    }

    #[test]
    fn schedule_requires_all_three_parameters() {
        let delivery = |chat, text: &str, interval_minutes| Delivery {
            chat,
            text: text.into(),
            interval_minutes,
            send_immediately: false,
        };
        assert_eq!(
            delivery(Some(-42), "test", Some(5)).into_schedule(),
            Some(Schedule {
                chat: -42,
                text: "test".into(),
                delay: Duration::from_secs(300),
            })
        );
        assert!(delivery(None, "test", Some(5)).into_schedule().is_none());
        assert!(delivery(Some(-42), "  ", Some(5)).into_schedule().is_none());
        assert!(delivery(Some(-42), "test", None).into_schedule().is_none());
    }

    #[test]
    fn accepts_group_and_user_ids_or_empty_field() {
        assert_eq!(parse_chat_id(" -42 "), Some(Some(-42)));
        assert_eq!(parse_chat_id("-1001234567890"), Some(Some(-1001234567890)));
        assert_eq!(parse_chat_id("8843614948"), Some(Some(8843614948)));
        assert_eq!(parse_chat_id(""), Some(None));
        for invalid in ["0", "-1000000000000", "-9223372036854775808", "oops"] {
            assert_eq!(parse_chat_id(invalid), None);
        }
        let form = SendForm {
            group_id: 8843614948,
            message_text: "test".into(),
        };
        assert!(check_message_to_send(Some(8843614948), "test", &form).is_ok());
    }
}
