use axum::http::{StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
struct WebAssets;

pub async fn serve_embedded_spa(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');

    // Never hijack API paths
    if path == "api" || path.starts_with("api/") {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }

    if !path.is_empty()
        && let Some(content) = WebAssets::get(path)
    {
        return asset_response(path, content.data.into_owned());
    }

    if let Some(index) = WebAssets::get("index.html") {
        return asset_response("index.html", index.data.into_owned());
    }

    (
        StatusCode::OK,
        Html(
            r#"<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Zhermex</title></head>
<body style="font-family:system-ui,sans-serif;background:#09090b;color:#fafafa;padding:2rem;">
  <h1>Zhermex API is running</h1>
  <p>The embedded web UI has not been built yet. Run <code>just build-web</code> or <code>just dev</code>.</p>
</body>
</html>"#,
        ),
    )
        .into_response()
}

fn asset_response(path: &str, bytes: Vec<u8>) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime.as_ref()),
            (header::CACHE_CONTROL, cache),
        ],
        bytes,
    )
        .into_response()
}
