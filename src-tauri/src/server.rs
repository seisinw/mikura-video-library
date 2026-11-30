use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde::Deserialize;
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::state::AppState;
use crate::{thumbs, transcode};

#[derive(Deserialize)]
struct Auth {
    t: String,
}

/// Start the local media server on 127.0.0.1 with a random port. Returns the port.
pub fn start(st: Arc<AppState>) -> anyhow::Result<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let app = Router::new()
        .route("/media/{id}", get(media))
        .route("/thumb/{id}", get(thumb))
        .with_state(st);
    tauri::async_runtime::spawn(async move {
        match tokio::net::TcpListener::from_std(listener) {
            Ok(l) => {
                if let Err(e) = axum::serve(l, app).await {
                    eprintln!("media server stopped: {e}");
                }
            }
            Err(e) => eprintln!("media server failed: {e}"),
        }
    });
    Ok(port)
}

async fn serve(path: PathBuf, req: Request) -> Response {
    // ServeFile's error type is Infallible; I/O errors become HTTP error responses.
    let Ok(res) = ServeFile::new(path).oneshot(req).await;
    let mut res = res.map(Body::new);
    res.headers_mut().insert("cache-control", "no-store".parse().unwrap());
    res
}

async fn media(State(st): State<Arc<AppState>>, Path(id): Path<i64>, Query(a): Query<Auth>, req: Request) -> Response {
    if a.t != st.token {
        return StatusCode::FORBIDDEN.into_response();
    }
    let st2 = st.clone();
    let path = tokio::task::spawn_blocking(move || transcode::media_path(&st2, id)).await.ok().flatten();
    match path {
        Some(p) => serve(p, req).await,
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn thumb(State(st): State<Arc<AppState>>, Path(id): Path<i64>, Query(a): Query<Auth>, req: Request) -> Response {
    if a.t != st.token {
        return StatusCode::FORBIDDEN.into_response();
    }
    let p = thumbs::thumb_file(&st, id);
    if !p.is_file() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut res = serve(p, req).await;
    res.headers_mut().insert("cache-control", "max-age=86400".parse().unwrap());
    res
}
