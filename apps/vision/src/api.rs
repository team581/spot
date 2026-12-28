//! HTTP API and static dashboard/docs hosting.

use std::convert::Infallible;
use std::path::Path as FsPath;
use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use futures_util::{StreamExt, stream};
use serde_json::{Map, Value};
use tower_http::services::{ServeDir, ServeFile};
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::app::{App, CalibrationView, ConfigView, DeviceStatus, Settings, Status};
use crate::calibration::{Board, Charuco};
use crate::network::{self, NetworkChange, NetworkStatus, Request};
use crate::recording::Recording;
use crate::system::SystemStatus;

type AppState = State<Arc<App>>;

#[derive(OpenApi)]
#[openapi(info(title = "Spot", description = "Spot vision service API"))]
struct Api;

fn router() -> OpenApiRouter<Arc<App>> {
    OpenApiRouter::with_openapi(Api::openapi())
        .routes(routes!(status))
        .routes(routes!(devices))
        .routes(routes!(preview))
        .routes(routes!(camera_stream))
        .routes(routes!(set_serial))
        .routes(routes!(config))
        .routes(routes!(set_overrides))
        .routes(routes!(settings, set_settings))
        .routes(routes!(recordings))
        .routes(routes!(system))
        .routes(routes!(board))
        .routes(routes!(calibration, start_calibration, stop_calibration))
        .routes(routes!(set_capturing))
        .routes(routes!(solve_calibration))
        .routes(routes!(network_status, apply_network))
        .routes(routes!(confirm_network))
        .routes(routes!(revert_network))
}

pub fn openapi() -> utoipa::openapi::OpenApi {
    router().split_for_parts().1
}

pub fn app(app: Arc<App>, web: Option<&FsPath>, docs: Option<&FsPath>) -> axum::Router {
    let (api, spec) = router().split_for_parts();
    let recordings = ServeDir::new(app.recorder().dir());
    let mut router = api
        .nest_service("/recordings", recordings)
        .route("/api/openapi.json", axum::routing::get(move || async move { Json(spec) }))
        .with_state(app);
    if let Some(docs) = docs {
        router = router.nest_service("/docs", ServeDir::new(docs));
    }
    if let Some(web) = web {
        // Client-side routes fall back to the dashboard's entry point.
        router = router
            .fallback_service(ServeDir::new(web).fallback(ServeFile::new(web.join("index.html"))));
    }
    router
}

/// Spot and camera status.
#[utoipa::path(get, path = "/api/status", responses((status = 200, body = Status)))]
async fn status(State(app): AppState) -> Json<Status> {
    Json(app.status())
}

/// Cameras plugged into Spot, whether or not they are configured.
#[utoipa::path(get, path = "/api/devices", responses((status = 200, body = Vec<DeviceStatus>)))]
async fn devices(State(app): AppState) -> Json<Vec<DeviceStatus>> {
    Json(app.devices())
}

#[derive(serde::Deserialize, utoipa::IntoParams)]
struct PreviewQuery {
    /// Device path from `/api/devices`.
    path: String,
}

/// Live MJPEG preview from an unassigned device, without changing configuration.
#[utoipa::path(get, path = "/api/devices/preview", params(PreviewQuery), responses((status = 200, content_type = "multipart/x-mixed-replace", body = Vec<u8>), (status = 409, body = String)))]
async fn preview(
    State(app): AppState,
    Query(query): Query<PreviewQuery>,
) -> Result<impl axum::response::IntoResponse, (StatusCode, String)> {
    let frames = app.preview(&query.path).map_err(conflict)?;
    Ok(mjpeg(frames))
}

/// Current JPEG frames from a configured camera.
#[utoipa::path(get, path = "/api/cameras/{name}/stream.mjpg", responses((status = 200, content_type = "multipart/x-mixed-replace", body = Vec<u8>), (status = 404, body = String)))]
async fn camera_stream(
    State(app): AppState,
    Path(name): Path<String>,
) -> Result<impl axum::response::IntoResponse, StatusCode> {
    app.camera_stream(&name).map(mjpeg).ok_or(StatusCode::NOT_FOUND)
}

fn mjpeg(
    frames: tokio::sync::watch::Receiver<Option<axum::body::Bytes>>,
) -> impl axum::response::IntoResponse {
    let body = stream::unfold(frames, |mut frames| async move {
        frames.changed().await.ok()?;
        let jpeg = frames.borrow_and_update().clone()?;
        let header = format!(
            "--spot-frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
            jpeg.len()
        );
        Some((Ok::<_, Infallible>([header.as_bytes(), &jpeg, b"\r\n"].concat()), frames))
    })
    .chain(stream::once(async { Ok(b"--spot-frame--\r\n".to_vec()) }));
    (
        [
            (header::CONTENT_TYPE, "multipart/x-mixed-replace; boundary=spot-frame"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        Body::from_stream(body),
    )
}

#[derive(serde::Deserialize, utoipa::ToSchema)]
struct SetSerial {
    /// Device node, from `/api/devices`.
    path: String,
    /// 1 to 48 ASCII letters and digits.
    #[schema(min_length = 1, max_length = 48, pattern = "^[A-Za-z0-9]+$")]
    serial: String,
}

/// Writes a SWYFT camera's serial to its flash, pausing any camera capturing from it.
/// The camera uses the new serial once it's replugged.
#[utoipa::path(post, path = "/api/devices/serial", request_body = SetSerial, responses((status = 204), (status = 409, body = String)))]
async fn set_serial(
    State(app): AppState,
    Json(request): Json<SetSerial>,
) -> Result<StatusCode, (StatusCode, String)> {
    if !crate::camera::swyft::valid_serial(&request.serial) {
        return Err(conflict("a serial must be 1 to 48 letters and digits".into()));
    }
    tokio::task::spawn_blocking(move || app.set_serial(&request.path, &request.serial))
        .await
        .map_err(|e| conflict(e.to_string()))?
        .map_err(conflict)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Robot config, dashboard overrides, and the merged result.
#[utoipa::path(get, path = "/api/config", responses((status = 200, body = ConfigView)))]
async fn config(State(app): AppState) -> Json<ConfigView> {
    Json(app.config())
}

/// Replaces the dashboard overrides.
#[utoipa::path(
    put,
    path = "/api/config/overrides",
    request_body(content = std::collections::HashMap<String, serde_json::Value>, description = "Deep-partial config; null removes a key"),
    responses((status = 200, body = ConfigView), (status = 422, body = String, description = "The merged config is invalid")),
)]
async fn set_overrides(
    State(app): AppState,
    Json(overrides): Json<Map<String, Value>>,
) -> Result<Json<ConfigView>, (StatusCode, String)> {
    app.set_overrides(overrides).map(Json).map_err(|e| (StatusCode::UNPROCESSABLE_ENTITY, e))
}

/// Jetson-local settings.
#[utoipa::path(get, path = "/api/settings", responses((status = 200, body = Settings)))]
async fn settings(State(app): AppState) -> Json<Settings> {
    Json(app.settings())
}

/// Saves Jetson-local settings, rejecting a calibration board that can't exist.
#[utoipa::path(put, path = "/api/settings", request_body = Settings, responses((status = 200, body = Settings), (status = 422, body = String)))]
async fn set_settings(
    State(app): AppState,
    Json(settings): Json<Settings>,
) -> Result<Json<Settings>, (StatusCode, String)> {
    app.set_settings(settings).map_err(|e| (StatusCode::UNPROCESSABLE_ENTITY, e))?;
    Ok(Json(app.settings()))
}

/// Saved WPILOG recordings, newest first. Download them from `/recordings/<name>`.
#[utoipa::path(get, path = "/api/recordings", responses((status = 200, body = Vec<Recording>)))]
async fn recordings(State(app): AppState) -> Json<Vec<Recording>> {
    Json(app.recorder().recordings())
}

/// CPU, memory, GPU, disk, and temperatures.
#[utoipa::path(get, path = "/api/system", responses((status = 200, body = SystemStatus)))]
async fn system(State(app): AppState) -> Json<SystemStatus> {
    Json(app.system())
}

type NetworkReply = Result<Json<NetworkStatus>, (StatusCode, String)>;

async fn network(request: Request) -> NetworkReply {
    network::request(&request).await.map(Json).map_err(|e| (StatusCode::CONFLICT, e))
}

/// Ethernet addressing.
#[utoipa::path(get, path = "/api/network", responses((status = 200, body = NetworkStatus), (status = 409, body = String)))]
async fn network_status() -> NetworkReply {
    network(Request::Status).await
}

/// Tries new Ethernet addressing. It rolls back unless confirmed within 90 seconds.
#[utoipa::path(post, path = "/api/network", request_body = NetworkChange, responses((status = 200, body = NetworkStatus), (status = 409, body = String)))]
async fn apply_network(Json(change): Json<NetworkChange>) -> NetworkReply {
    network(Request::Apply(change)).await
}

/// Keeps the pending Ethernet change.
#[utoipa::path(post, path = "/api/network/confirm", responses((status = 200, body = NetworkStatus), (status = 409, body = String)))]
async fn confirm_network() -> NetworkReply {
    network(Request::Confirm).await
}

/// Rolls back the pending Ethernet change.
#[utoipa::path(post, path = "/api/network/revert", responses((status = 200, body = NetworkStatus), (status = 409, body = String)))]
async fn revert_network() -> NetworkReply {
    network(Request::Revert).await
}

type CalibrationReply = Result<Json<CalibrationView>, (StatusCode, String)>;

fn conflict(error: String) -> (StatusCode, String) {
    (StatusCode::CONFLICT, error)
}

/// A preview of a ChArUco board, to check its geometry against a physical board.
#[utoipa::path(get, path = "/api/calibration/board.png", params(Board), responses((status = 200, content_type = "image/png", body = Vec<u8>), (status = 409, body = String)))]
async fn board(
    Query(board): Query<Board>,
) -> Result<impl axum::response::IntoResponse, (StatusCode, String)> {
    let png = Charuco::new(&board).and_then(|mut charuco| charuco.png()).map_err(conflict)?;
    Ok(([(axum::http::header::CONTENT_TYPE, "image/png")], png))
}

/// The camera's calibration session.
#[utoipa::path(get, path = "/api/calibration/{camera}", params(("camera" = String, Path)), responses((status = 200, body = CalibrationView), (status = 409, body = String)))]
async fn calibration(State(app): AppState, Path(camera): Path<String>) -> CalibrationReply {
    app.calibration(&camera).map(Json).map_err(conflict)
}

/// Starts calibrating a camera with the configured board, discarding any earlier session.
#[utoipa::path(post, path = "/api/calibration/{camera}", params(("camera" = String, Path)), responses((status = 200, body = CalibrationView), (status = 409, body = String)))]
async fn start_calibration(State(app): AppState, Path(camera): Path<String>) -> CalibrationReply {
    app.start_calibration(&camera).map(Json).map_err(conflict)
}

/// Ends a calibration session.
#[utoipa::path(delete, path = "/api/calibration/{camera}", params(("camera" = String, Path)), responses((status = 204)))]
async fn stop_calibration(State(app): AppState, Path(camera): Path<String>) -> StatusCode {
    app.stop_calibration(&camera);
    StatusCode::NO_CONTENT
}

/// Pauses or resumes capturing views automatically as the board moves.
#[utoipa::path(
    put,
    path = "/api/calibration/{camera}/capturing",
    params(("camera" = String, Path)),
    request_body(content = bool, content_type = "application/json"),
    responses((status = 200, body = CalibrationView), (status = 409, body = String)),
)]
async fn set_capturing(
    State(app): AppState,
    Path(camera): Path<String>,
    Json(capturing): Json<bool>,
) -> CalibrationReply {
    app.set_capturing(&camera, capturing).map(Json).map_err(conflict)
}

/// Solves for intrinsics from the captured views. Apply the result as an override.
#[utoipa::path(post, path = "/api/calibration/{camera}/solve", params(("camera" = String, Path)), responses((status = 200, body = CalibrationView), (status = 409, body = String)))]
async fn solve_calibration(State(app): AppState, Path(camera): Path<String>) -> CalibrationReply {
    tokio::task::spawn_blocking(move || app.solve_calibration(&camera))
        .await
        .map_err(|e| conflict(e.to_string()))?
        .map(Json)
        .map_err(conflict)
}
