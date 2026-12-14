//! Chat file uploads (issue #28): upload draft attachments, stream them to the
//! LLM with per-message inline limits, and serve/delete them per profile.

use std::collections::{HashMap, HashSet};
use std::path::Path as FsPath;
use std::path::PathBuf;

use axum::Json;
use axum::body::Body;
use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use utoipa::ToSchema;
use uuid::Uuid;
use zhermex_core::ZhermexError;
use zhermex_core::config::UploadsConfig;
use zhermex_core::profile::ProfileLayout;
use zhermex_core::traits::{ChatMessage, ContentPart};
use zhermex_storage::{AttachmentRecord, ProfileStore};

use crate::auth::AuthContext;
use crate::error::{ApiError, ErrorBody};
use crate::state::AppState;

/// Magic-byte sniff window (covers all signatures checked below).
const MAGIC_SNIFF_LEN: usize = 32;
const MAX_FILENAME_CHARS: usize = 180;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, ToSchema)]
pub struct AttachmentUploadResponse {
    pub id: String,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: u64,
    pub is_image: bool,
    pub created_at: String,
    pub url: String,
}

/// Strips path separators, NUL/control characters and leading dots; clamps the
/// length and falls back to a fixed name so the result is always a safe single
/// path component.
pub fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !matches!(c, '/' | '\\') && !c.is_control())
        .collect();
    let without_leading_dots = cleaned.trim_start_matches('.');
    let truncated: String = without_leading_dots
        .chars()
        .take(MAX_FILENAME_CHARS)
        .collect();
    let name = truncated.trim();
    if name.is_empty() {
        "attachment".to_string()
    } else {
        name.to_string()
    }
}

pub fn detect_magic_image_mime(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

/// Only well-known raster formats may be inlined into prompts or served as
/// `inline`; never SVG or any text format (they can carry scripts).
pub fn is_safe_inline_image(mime: &str) -> bool {
    matches!(
        mime,
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    )
}

pub fn resolve_mime(head: &[u8], filename: &str, declared: Option<&str>) -> String {
    if let Some(mime) = detect_magic_image_mime(head) {
        return mime.to_string();
    }
    if let Some(mime) = mime_guess::from_path(filename).first_raw() {
        return mime.to_string();
    }
    match declared {
        Some(mime) if !mime.trim().is_empty() && mime != "application/octet-stream" => {
            mime.to_string()
        }
        _ => "application/octet-stream".to_string(),
    }
}

/// Escapes `"` and `\` and drops non-printable-ASCII bytes so the value is
/// always a valid HTTP header (RFC 6266 fallback filename form).
pub fn content_disposition_header(mime: &str, filename: &str) -> String {
    let disposition = if is_safe_inline_image(mime) {
        "inline"
    } else {
        "attachment"
    };
    let safe: String = filename
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control())
        .collect::<Vec<_>>()
        .into_iter()
        .collect::<String>()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("{disposition}; filename=\"{safe}\"")
}

fn too_large_response(limit: u64) -> Response {
    (
        StatusCode::PAYLOAD_TOO_LARGE,
        Json(ErrorBody {
            error: format!("uploaded file exceeds the configured limit of {limit} bytes"),
        }),
    )
        .into_response()
}

fn multipart_error(err: axum::extract::multipart::MultipartError) -> ApiError {
    ApiError(ZhermexError::Validation(format!(
        "invalid multipart body: {err}"
    )))
}

fn io_error(err: std::io::Error) -> ApiError {
    ApiError(ZhermexError::from(err))
}

#[utoipa::path(
    post,
    path = "/api/v1/attachments",
    request_body(
        content_type = "multipart/form-data",
        description = "Required binary field 'file' and optional text field 'session_id'"
    ),
    responses(
        (status = 201, body = AttachmentUploadResponse),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 413, body = ErrorBody)
    )
)]
pub async fn upload_attachment(
    State(state): State<AppState>,
    auth: AuthContext,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let req_id = auth.request_id.as_deref().unwrap_or("");
    // UploadsConfig is Copy: read it without holding the config lock.
    let max_file_bytes = state.config.read().await.uploads.max_file_bytes.max(1);
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let uploads_dir = layout.uploads_dir();
    tokio::fs::create_dir_all(&uploads_dir)
        .await
        .map_err(io_error)?;

    let mut filename = String::new();
    let mut declared_mime: Option<String> = None;
    let mut session_id: Option<String> = None;
    let mut file_field_seen = false;
    let mut size_bytes: u64 = 0;
    let mut head = [0u8; MAGIC_SNIFF_LEN];
    let mut head_len = 0usize;
    let mut hasher = Sha256::new();
    // Temporary name so a partially-written file can never collide with a
    // committed attachment id.
    let temp_path = uploads_dir.join(format!(".upload-{}.part", Uuid::now_v7()));
    let mut out_file = tokio::fs::File::create(&temp_path)
        .await
        .map_err(io_error)?;

    while let Some(mut field) = multipart.next_field().await.map_err(multipart_error)? {
        match field.name().unwrap_or_default() {
            "file" => {
                file_field_seen = true;
                filename = sanitize_filename(field.file_name().unwrap_or(""));
                declared_mime = field.content_type().map(str::to_string);
                while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
                    if size_bytes + chunk.len() as u64 > max_file_bytes {
                        drop(out_file);
                        let _ = tokio::fs::remove_file(&temp_path).await;
                        tracing::warn!(event = "attachment.rejected", request_id = %req_id, profile = %auth.active_profile.slug, user_id = %auth.user.id, reason = "too_large", mime_type = declared_mime.as_deref().unwrap_or(""), size_bytes, "attachment.rejected");
                        return Ok(too_large_response(max_file_bytes));
                    }
                    if head_len < MAGIC_SNIFF_LEN {
                        let take = (MAGIC_SNIFF_LEN - head_len).min(chunk.len());
                        head[head_len..head_len + take].copy_from_slice(&chunk[..take]);
                        head_len += take;
                    }
                    hasher.update(&chunk);
                    size_bytes += chunk.len() as u64;
                    out_file.write_all(&chunk).await.map_err(io_error)?;
                }
            }
            "session_id" => {
                let text = field.text().await.map_err(multipart_error)?;
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    session_id = Some(trimmed.to_string());
                }
            }
            _ => {}
        }
    }

    async fn discard_temp(path: &FsPath) {
        let _ = tokio::fs::remove_file(path).await;
    }

    if !file_field_seen {
        discard_temp(&temp_path).await;
        tracing::warn!(event = "attachment.rejected", request_id = %req_id, profile = %auth.active_profile.slug, user_id = %auth.user.id, reason = "missing_file_field", mime_type = "", size_bytes = 0u64, "attachment.rejected");
        return Err(ApiError(ZhermexError::Validation(
            "multipart field 'file' is required".to_string(),
        )));
    }
    if size_bytes == 0 {
        discard_temp(&temp_path).await;
        tracing::warn!(event = "attachment.rejected", request_id = %req_id, profile = %auth.active_profile.slug, user_id = %auth.user.id, reason = "empty_file", mime_type = declared_mime.as_deref().unwrap_or(""), size_bytes = 0u64, "attachment.rejected");
        return Err(ApiError(ZhermexError::Validation(
            "uploaded file is empty".to_string(),
        )));
    }
    if let Some(sid) = &session_id
        && store.get_session(sid)?.is_none()
    {
        discard_temp(&temp_path).await;
        return Err(ApiError(ZhermexError::NotFound(format!(
            "session '{sid}' not found"
        ))));
    }

    out_file.flush().await.map_err(io_error)?;
    drop(out_file);

    let mime_type = resolve_mime(&head[..head_len], &filename, declared_mime.as_deref());
    let sha256_hex = hex::encode(hasher.finalize());
    let id = Uuid::now_v7().to_string();
    let final_path = uploads_dir.join(&id);
    tokio::fs::rename(&temp_path, &final_path)
        .await
        .map_err(io_error)?;

    let record = store.insert_attachment(
        &id,
        session_id.as_deref(),
        &filename,
        &mime_type,
        size_bytes,
        &id,
        &sha256_hex,
    );
    if let Err(err) = record {
        let _ = tokio::fs::remove_file(&final_path).await;
        return Err(ApiError::from(err));
    }
    let record = record.expect("checked above");

    // Metadata only: file content and the original filename are never logged.
    tracing::info!(event = "attachment.uploaded", request_id = %req_id, profile = %auth.active_profile.slug, user_id = %auth.user.id, attachment_id = %record.id, mime_type = %record.mime_type, size_bytes = record.size_bytes, "attachment.uploaded");

    Ok((
        StatusCode::CREATED,
        Json(AttachmentUploadResponse {
            id: id.clone(),
            filename: record.filename,
            is_image: is_safe_inline_image(&record.mime_type),
            mime_type: record.mime_type,
            size_bytes: record.size_bytes,
            created_at: record.created_at,
            url: format!("/api/v1/attachments/{id}"),
        }),
    )
        .into_response())
}

#[utoipa::path(
    get,
    path = "/api/v1/attachments/{id}",
    params(("id" = String, Path, description = "Attachment ID")),
    responses(
        (status = 200, description = "Attachment bytes"),
        (status = 404, body = ErrorBody)
    )
)]
pub async fn get_attachment(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let rec = store.get_attachment(&id)?.ok_or_else(|| {
        ApiError(ZhermexError::NotFound(format!(
            "attachment '{id}' not found"
        )))
    })?;

    let path = layout.uploads_dir().join(&rec.storage_name);
    let file = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(ApiError(ZhermexError::NotFound(format!(
                "attachment '{id}' file is missing on disk"
            ))));
        }
        Err(err) => return Err(ApiError::from(ZhermexError::from(err))),
    };
    let content_length = file
        .metadata()
        .await
        .map_err(|e| ApiError(ZhermexError::from(e)))?
        .len();

    // Stream the file instead of buffering it fully in RAM.
    let stream = tokio_util::io::ReaderStream::new(file);

    let disposition = content_disposition_header(&rec.mime_type, &rec.filename);
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_str(&rec.mime_type)
            .unwrap_or(header::HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        header::HeaderValue::from_str(&disposition)
            .unwrap_or(header::HeaderValue::from_static("attachment")),
    );
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("private, max-age=31536000, immutable"),
    );
    headers.insert(
        header::CONTENT_LENGTH,
        header::HeaderValue::from(content_length),
    );

    Ok((StatusCode::OK, headers, Body::from_stream(stream)).into_response())
}

#[utoipa::path(
    delete,
    path = "/api/v1/attachments/{id}",
    params(("id" = String, Path, description = "Attachment ID")),
    responses(
        (status = 204),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody)
    )
)]
pub async fn delete_attachment(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let req_id = auth.request_id.as_deref().unwrap_or("");
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let rec = store.get_attachment(&id)?.ok_or_else(|| {
        ApiError(ZhermexError::NotFound(format!(
            "attachment '{id}' not found"
        )))
    })?;
    if rec.message_id.is_some() {
        return Err(ApiError(ZhermexError::Conflict(
            "cannot delete an attachment already linked to a message".to_string(),
        )));
    }
    let deleted = store.delete_unattached_attachment(&id)?;
    if deleted.is_none() {
        return Err(ApiError(ZhermexError::NotFound(format!(
            "attachment '{id}' not found"
        ))));
    }
    tracing::info!(event = "attachment.deleted", request_id = %req_id, profile = %auth.active_profile.slug, user_id = %auth.user.id, attachment_id = %id, "attachment.deleted");
    let path = layout.uploads_dir().join(&rec.storage_name);
    if let Err(err) = tokio::fs::remove_file(&path).await
        && err.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(error = %err, attachment = %id, "failed to remove attachment file");
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Validates a message's parts against the live uploads limits, normalizing
/// every `Attachment` part to the authoritative DB metadata. Returns the
/// normalized parts plus the unique attachment ids (send order preserved).
pub fn validate_and_normalize_parts(
    store: &ProfileStore,
    parts: Vec<ContentPart>,
    limits: &UploadsConfig,
) -> zhermex_core::Result<(Vec<ContentPart>, Vec<String>)> {
    let has_content = parts.iter().any(|p| match p {
        ContentPart::Text { text } => !text.trim().is_empty(),
        ContentPart::Attachment { .. }
        | ContentPart::ImageUrl { .. }
        | ContentPart::EmbedUrl { .. } => true,
        _ => false,
    });
    if parts.is_empty() || !has_content {
        return Err(ZhermexError::Validation(
            "message content must not be empty".to_string(),
        ));
    }

    let ids: Vec<String> = parts
        .iter()
        .filter_map(|p| match p {
            ContentPart::Attachment { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect();
    if ids.len() > limits.max_files_per_message {
        return Err(ZhermexError::Validation(format!(
            "too many attachments: {} (limit {})",
            ids.len(),
            limits.max_files_per_message
        )));
    }

    let records = store.get_attachments_by_ids(&ids)?;
    let by_id: HashMap<&str, &AttachmentRecord> =
        records.iter().map(|r| (r.id.as_str(), r)).collect();
    for id in &ids {
        if !by_id.contains_key(id.as_str()) {
            return Err(ZhermexError::Validation(format!(
                "attachment '{id}' not found"
            )));
        }
    }
    let total: u64 = records.iter().map(|r| r.size_bytes).sum();
    if total > limits.max_message_total_bytes {
        return Err(ZhermexError::Validation(format!(
            "attachments total {total} bytes exceeds the per-message limit of {} bytes",
            limits.max_message_total_bytes
        )));
    }

    let mut unique_ids: Vec<String> = Vec::new();
    let normalized = parts
        .into_iter()
        .map(|p| match p {
            ContentPart::Attachment { id, .. } => {
                // Unwrap-free: existence was verified above.
                let rec = by_id.get(id.as_str()).copied().ok_or_else(|| {
                    ZhermexError::Validation(format!("attachment '{id}' not found"))
                })?;
                if !unique_ids.contains(&id) {
                    unique_ids.push(id.clone());
                }
                Ok(ContentPart::Attachment {
                    id: rec.id.clone(),
                    filename: rec.filename.clone(),
                    mime_type: rec.mime_type.clone(),
                    size_bytes: rec.size_bytes,
                })
            }
            ContentPart::EmbedUrl { url } => {
                let valid = parse_embed_media_url(url.trim()).ok_or_else(|| {
                    ZhermexError::Validation("invalid embed_url (must be http/https)".to_string())
                })?;
                Ok(ContentPart::EmbedUrl { url: valid })
            }
            other => Ok(other),
        })
        .collect::<zhermex_core::Result<Vec<_>>>()?;

    Ok((normalized, unique_ids))
}

/// Result of parsing an assistant response for Hermes-style `MEDIA:<path>`
/// directives: the text with directives removed, the imported attachment parts,
/// and the new attachment ids (in message order).
#[derive(Debug, Default)]
pub struct ExtractedAssistantMedia {
    pub cleaned_text: String,
    pub attachments: Vec<ContentPart>,
    pub attachment_ids: Vec<String>,
}

/// Canonical roots an assistant `MEDIA:` directive may reference: the profile
/// workspace, the OS temp dir, and (on Unix) `/tmp`. Missing roots are skipped
/// rather than treated as an error.
fn allowed_media_roots(layout: &ProfileLayout) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(workspace) = std::fs::canonicalize(layout.workspace_dir())
        && !roots.contains(&workspace)
    {
        roots.push(workspace);
    }
    if let Ok(temp) = std::fs::canonicalize(std::env::temp_dir())
        && !roots.contains(&temp)
    {
        roots.push(temp);
    }
    #[cfg(unix)]
    {
        // macOS resolves `/tmp` to `/private/tmp` while `temp_dir()` is under
        // `/var/folders/...`, so keep both explicitly.
        if let Ok(tmp) = std::fs::canonicalize("/tmp")
            && !roots.contains(&tmp)
        {
            roots.push(tmp);
        }
    }
    roots
}

/// Detect the start of a Markdown fenced code block on a line (leading
/// whitespace already trimmed): 3+ backticks or tildes. Returns the fence char
/// and its run length.
fn opening_fence(trimmed_start: &str) -> Option<(char, usize)> {
    let first = trimmed_start.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed_start.chars().take_while(|c| *c == first).count();
    if count < 3 {
        return None;
    }
    // CommonMark: backtick fence info strings cannot contain backticks
    // (otherwise the line is an inline code span like ```` ```foo``` ````).
    if first == '`' && trimmed_start[count..].contains('`') {
        return None;
    }
    Some((first, count))
}

/// A closing fence is a run of >= `fence_len` occurrences of the same char,
/// optionally followed by whitespace only. `trimmed_start` is already trimmed.
fn is_closing_fence(trimmed_start: &str, fence_char: char, fence_len: usize) -> bool {
    let count = trimmed_start
        .chars()
        .take_while(|c| *c == fence_char)
        .count();
    if count < fence_len {
        return false;
    }
    // Fence chars are ASCII, so `count` is a valid byte offset.
    trimmed_start[count..].trim().is_empty()
}

/// Strips one matching pair of surrounding `"..."`, `'...'` or `` `...` ``.
fn strip_surrounding_delimiters(s: &str) -> Option<&str> {
    if s.len() < 2 {
        return None;
    }
    for delim in ['"', '\'', '`'] {
        if s.starts_with(delim) && s.ends_with(delim) {
            return Some(&s[1..s.len() - 1]);
        }
    }
    None
}

const MAX_EMBED_URL_BYTES: usize = 2048;

/// Non-embeddable URI schemes are never imported as local files; the line is kept.
fn is_unhandled_media_scheme(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.starts_with("data:")
        || lower.starts_with("file://")
        || lower.starts_with("javascript:")
        || lower.starts_with("blob:")
        || lower.starts_with("vbscript:")
}

/// Validates an external `http://` or `https://` URL for `MEDIA:<url>` iframe embedding.
/// Rejects embedded credentials, control/whitespace characters, empty hosts, and non-HTTP schemes.
fn parse_embed_media_url(s: &str) -> Option<String> {
    if s.is_empty() || s.len() > MAX_EMBED_URL_BYTES {
        return None;
    }
    if s.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return None;
    }
    let base = s.split_once('#').map(|(before, _)| before).unwrap_or(s);
    let uri: axum::http::Uri = base.parse().ok()?;
    let scheme = uri.scheme_str()?.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = uri.authority()?;
    if authority.host().is_empty() || authority.as_str().contains('@') {
        return None;
    }
    Some(s.to_string())
}

/// Rejects a `MEDIA:` directive while keeping the original line. Only opaque
/// metadata is logged — never the path or filename (PII).
fn reject_media(layout: &ProfileLayout, session_id: &str, reason: &'static str) {
    tracing::warn!(
        event = "assistant_media.rejected",
        profile = %layout.slug(),
        session_id = %session_id,
        reason,
        "assistant_media.rejected"
    );
}

/// Copies a canonical local file into the profile uploads dir, enforcing the
/// per-file and remaining-total byte limits while streaming (guards against a
/// file that grows between `metadata()` and the copy). Registers the DB row and
/// returns the attachment part.
async fn import_local_media_file(
    store: &ProfileStore,
    layout: &ProfileLayout,
    session_id: &str,
    canonical_path: &FsPath,
    max_file_bytes: u64,
    remaining_total_bytes: u64,
) -> zhermex_core::Result<ContentPart> {
    let uploads_dir = layout.uploads_dir();
    tokio::fs::create_dir_all(&uploads_dir).await?;

    let filename = sanitize_filename(
        canonical_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(""),
    );
    let temp_path = uploads_dir.join(format!(".media-{}.part", Uuid::now_v7()));
    let mut src = tokio::fs::File::open(canonical_path).await?;
    let mut out = tokio::fs::File::create(&temp_path).await?;

    let mut head = [0u8; MAGIC_SNIFF_LEN];
    let mut head_len = 0usize;
    let mut hasher = Sha256::new();
    let mut size_bytes: u64 = 0;
    let mut buf = vec![0u8; 64 * 1024];

    loop {
        let n = src.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        size_bytes = size_bytes.saturating_add(n as u64);
        if size_bytes > max_file_bytes || size_bytes > remaining_total_bytes {
            drop(out);
            let _ = tokio::fs::remove_file(&temp_path).await;
            return Err(ZhermexError::Validation(
                "assistant media exceeds the configured limits".to_string(),
            ));
        }
        if head_len < MAGIC_SNIFF_LEN {
            let take = (MAGIC_SNIFF_LEN - head_len).min(n);
            head[head_len..head_len + take].copy_from_slice(&buf[..take]);
            head_len += take;
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n]).await?;
    }

    if size_bytes == 0 {
        drop(out);
        let _ = tokio::fs::remove_file(&temp_path).await;
        return Err(ZhermexError::Validation(
            "assistant media file is empty".to_string(),
        ));
    }

    out.flush().await?;
    drop(out);

    let mime_type = resolve_mime(&head[..head_len], &filename, None);
    let sha256_hex = hex::encode(hasher.finalize());
    let id = Uuid::now_v7().to_string();
    let final_path = uploads_dir.join(&id);
    tokio::fs::rename(&temp_path, &final_path).await?;

    let record = match store.insert_attachment(
        &id,
        Some(session_id),
        &filename,
        &mime_type,
        size_bytes,
        &id,
        &sha256_hex,
    ) {
        Ok(record) => record,
        Err(err) => {
            let _ = tokio::fs::remove_file(&final_path).await;
            return Err(err);
        }
    };

    tracing::info!(
        event = "assistant_media.attached",
        profile = %layout.slug(),
        session_id = %session_id,
        attachment_id = %record.id,
        mime_type = %record.mime_type,
        size_bytes = record.size_bytes,
        "assistant_media.attached"
    );

    Ok(ContentPart::Attachment {
        id: record.id,
        filename: record.filename,
        mime_type: record.mime_type,
        size_bytes: record.size_bytes,
    })
}

/// Extracts Hermes-style `MEDIA:<path>` directives from an assistant response,
/// imports each allowed local file as a profile attachment, and returns the
/// cleaned text plus the new attachment parts.
pub async fn extract_assistant_media_directives(
    store: &ProfileStore,
    layout: &ProfileLayout,
    session_id: &str,
    raw_text: &str,
    limits: &UploadsConfig,
) -> ExtractedAssistantMedia {
    let roots = allowed_media_roots(layout);
    extract_assistant_media_directives_with_roots(
        store, layout, session_id, raw_text, limits, &roots,
    )
    .await
}

/// Same as [`extract_assistant_media_directives`] but with explicit allowed
/// roots (exposed for deterministic tests of containment/rejection).
pub async fn extract_assistant_media_directives_with_roots(
    store: &ProfileStore,
    layout: &ProfileLayout,
    session_id: &str,
    raw_text: &str,
    limits: &UploadsConfig,
    allowed_roots: &[PathBuf],
) -> ExtractedAssistantMedia {
    let mut extracted = ExtractedAssistantMedia::default();
    let mut surviving: Vec<&str> = Vec::new();
    let mut imported_paths: HashSet<PathBuf> = HashSet::new();
    let mut embedded_urls: HashSet<String> = HashSet::new();
    let mut total_bytes: u64 = 0;
    let mut stripped_any = false;
    let mut fence: Option<(char, usize)> = None;
    let max_file_bytes = limits.max_file_bytes.max(1);
    let max_files = limits.max_files_per_message;

    for line in raw_text.split('\n') {
        let trimmed_start = line.trim_start();

        // Inside a fenced block: only a matching closing fence toggles state,
        // and no line is ever treated as a directive.
        if let Some((fence_char, fence_len)) = fence {
            if is_closing_fence(trimmed_start, fence_char, fence_len) {
                fence = None;
            }
            surviving.push(line);
            continue;
        }
        if let Some(opened) = opening_fence(trimmed_start) {
            fence = Some(opened);
            surviving.push(line);
            continue;
        }

        let trimmed = line.trim();
        let Some(rest_raw) = trimmed.strip_prefix("MEDIA:") else {
            surviving.push(line);
            continue;
        };

        let mut rest = rest_raw.trim();
        if let Some(inner) = strip_surrounding_delimiters(rest) {
            rest = inner.trim();
        }

        if rest.is_empty() || is_unhandled_media_scheme(rest) {
            surviving.push(line);
            continue;
        }

        let rest_lower = rest.to_ascii_lowercase();
        if rest_lower.starts_with("http://") || rest_lower.starts_with("https://") {
            let Some(valid_url) = parse_embed_media_url(rest) else {
                reject_media(layout, session_id, "invalid_embed_url");
                surviving.push(line);
                continue;
            };
            if embedded_urls.contains(&valid_url) {
                stripped_any = true;
                continue;
            }
            if extracted.attachments.len() >= max_files {
                reject_media(layout, session_id, "too_many_files");
                surviving.push(line);
                continue;
            }
            embedded_urls.insert(valid_url.clone());
            extracted
                .attachments
                .push(ContentPart::EmbedUrl { url: valid_url });
            stripped_any = true;
            continue;
        }

        let candidate = if FsPath::new(rest).is_absolute() {
            PathBuf::from(rest)
        } else {
            layout.workspace_dir().join(rest)
        };
        let canonical = match tokio::fs::canonicalize(&candidate).await {
            Ok(path) => path,
            Err(_) => {
                reject_media(layout, session_id, "not_found");
                surviving.push(line);
                continue;
            }
        };

        if !allowed_roots.iter().any(|root| canonical.starts_with(root)) {
            reject_media(layout, session_id, "path_not_allowed");
            surviving.push(line);
            continue;
        }

        // A path emitted twice in the same response is imported once; the
        // duplicate directive line is still removed.
        if imported_paths.contains(&canonical) {
            stripped_any = true;
            continue;
        }

        if extracted.attachments.len() >= max_files {
            reject_media(layout, session_id, "too_many_files");
            surviving.push(line);
            continue;
        }

        let meta = match tokio::fs::metadata(&canonical).await {
            Ok(meta) => meta,
            Err(_) => {
                reject_media(layout, session_id, "not_found");
                surviving.push(line);
                continue;
            }
        };
        if !meta.is_file() {
            reject_media(layout, session_id, "not_a_file");
            surviving.push(line);
            continue;
        }
        if meta.len() == 0 {
            reject_media(layout, session_id, "empty_file");
            surviving.push(line);
            continue;
        }
        if meta.len() > max_file_bytes {
            reject_media(layout, session_id, "too_large");
            surviving.push(line);
            continue;
        }
        if total_bytes.saturating_add(meta.len()) > limits.max_message_total_bytes {
            reject_media(layout, session_id, "message_total_too_large");
            surviving.push(line);
            continue;
        }

        let remaining_total_bytes = limits.max_message_total_bytes.saturating_sub(total_bytes);
        match import_local_media_file(
            store,
            layout,
            session_id,
            &canonical,
            max_file_bytes,
            remaining_total_bytes,
        )
        .await
        {
            Ok(part) => {
                if let ContentPart::Attachment { id, size_bytes, .. } = &part {
                    total_bytes = total_bytes.saturating_add(*size_bytes);
                    extracted.attachment_ids.push(id.clone());
                }
                extracted.attachments.push(part);
                imported_paths.insert(canonical);
                stripped_any = true;
            }
            Err(_) => {
                reject_media(layout, session_id, "import_failed");
                surviving.push(line);
            }
        }
    }

    extracted.cleaned_text = if stripped_any {
        surviving.join("\n").trim_end().to_string()
    } else {
        raw_text.to_string()
    };
    extracted
}

/// Replaces every `Attachment` part of each message with LLM-ready content:
/// a path reference, an inlined text block, or a base64 data URL for safe
/// raster images. Purely transient — the DB rows are never mutated.
pub async fn hydrate_messages_for_llm(
    store: &ProfileStore,
    layout: &ProfileLayout,
    messages: Vec<ChatMessage>,
    limits: &UploadsConfig,
    model_supports_vision: Option<bool>,
    has_vision_tool: bool,
) -> Vec<ChatMessage> {
    let uploads_dir = layout.uploads_dir();
    let mut out = Vec::with_capacity(messages.len());
    for mut msg in messages {
        // Inline budget is per message, not per conversation.
        let mut remaining_inline_budget = limits.max_inline_total_bytes;
        let mut hydrated = Vec::with_capacity(msg.parts.len());
        for part in std::mem::take(&mut msg.parts) {
            match part {
                ContentPart::Attachment {
                    id,
                    filename,
                    mime_type,
                    size_bytes,
                } => {
                    // Assistant turns keep only a concise marker: never re-read
                    // disk, inline images, or dump file contents into history.
                    if msg.role == zhermex_core::traits::MessageRole::Assistant {
                        hydrated.push(ContentPart::Text {
                            text: format!(
                                "[Attached media: \"{filename}\" ({mime_type}, {size_bytes} bytes)]"
                            ),
                        });
                        continue;
                    }
                    let rec = store.get_attachment(&id).ok().flatten();
                    let path = match &rec {
                        Some(r) => uploads_dir.join(&r.storage_name),
                        None => uploads_dir.join(&id),
                    };
                    if rec.is_none() || !path.exists() {
                        hydrated.push(ContentPart::Text {
                            text: format!(
                                "[Attached file \"{filename}\" is no longer available on disk]"
                            ),
                        });
                        continue;
                    }
                    let abs_path = path.canonicalize().unwrap_or_else(|_| path.clone());
                    if is_safe_inline_image(&mime_type) {
                        if model_supports_vision != Some(false) {
                            match tokio::fs::read(&path).await {
                                Ok(bytes) => {
                                    let b64 =
                                        base64::engine::general_purpose::STANDARD.encode(&bytes);
                                    hydrated.push(ContentPart::Text {
                                        text: format!(
                                            "[Attached image: \"{filename}\" ({mime_type}, {size_bytes} bytes), saved at {}]",
                                            abs_path.display()
                                        ),
                                    });
                                    hydrated.push(ContentPart::ImageUrl {
                                        url: format!("data:{mime_type};base64,{b64}"),
                                    });
                                }
                                Err(_) => hydrated.push(ContentPart::Text {
                                    text: format!(
                                        "[Attached image \"{filename}\" is no longer available on disk]"
                                    ),
                                }),
                            }
                        } else {
                            let note = if has_vision_tool {
                                format!(
                                    "[Attached image: \"{filename}\" ({mime_type}, {size_bytes} bytes), saved at {}. Note: the active model does not support direct image input; use the vision_analyze tool with this file path to inspect it.]",
                                    abs_path.display()
                                )
                            } else {
                                format!(
                                    "[Attached image: \"{filename}\" ({mime_type}, {size_bytes} bytes), saved at {}. Note: the active model does not support direct image input.]",
                                    abs_path.display()
                                )
                            };
                            hydrated.push(ContentPart::Text { text: note });
                        }
                    } else if size_bytes <= limits.max_inline_text_bytes
                        && size_bytes <= remaining_inline_budget
                        && let Ok(bytes) = tokio::fs::read(&path).await
                        && !bytes.contains(&0)
                        && std::str::from_utf8(&bytes).is_ok()
                    {
                        remaining_inline_budget -= size_bytes;
                        let content = String::from_utf8_lossy(&bytes);
                        hydrated.push(ContentPart::Text {
                            text: format!(
                                "[Attached file: \"{filename}\" ({mime_type}, {size_bytes} bytes), saved at {}]\n```\n{content}\n```",
                                abs_path.display()
                            ),
                        });
                    } else {
                        hydrated.push(ContentPart::Text {
                            text: format!(
                                "[Attached file: \"{filename}\" ({mime_type}, {size_bytes} bytes), saved at {}. Use read_file or shell tools to inspect its contents.]",
                                abs_path.display()
                            ),
                        });
                    }
                }
                ContentPart::EmbedUrl { url } => {
                    hydrated.push(ContentPart::Text {
                        text: format!("[Embedded URL: {url}]"),
                    });
                }
                other => hydrated.push(other),
            }
        }
        msg.parts = hydrated;
        out.push(msg);
    }
    out
}

/// Best-effort vision-capability lookup for the active model, used only when a
/// message actually carries an image attachment (zero extra latency otherwise).
/// `None` = unknown: hydrate optimistically (send the image anyway).
pub(crate) async fn probe_model_vision(
    provider: &dyn zhermex_core::traits::LlmProvider,
    model_name: &str,
) -> Option<bool> {
    match tokio::time::timeout(std::time::Duration::from_secs(3), provider.list_models()).await {
        Ok(Ok(models)) => models
            .into_iter()
            .find(|m| m.id == model_name)
            .and_then(|m| m.supports_vision),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_filename_strips_paths_and_control_chars() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "etcpasswd");
        assert_eq!(sanitize_filename("a/b\\c.txt"), "abc.txt");
        assert_eq!(sanitize_filename("..hidden"), "hidden");
        assert_eq!(sanitize_filename("bad\u{0000}name"), "badname");
        assert_eq!(sanitize_filename(""), "attachment");
        assert_eq!(sanitize_filename("..."), "attachment");
        let long = "x".repeat(400);
        assert_eq!(sanitize_filename(&long).chars().count(), 180);
    }

    #[test]
    fn detect_magic_image_mime_matches_signatures() {
        assert_eq!(
            detect_magic_image_mime(b"\x89PNG\r\n\x1a\nrest"),
            Some("image/png")
        );
        assert_eq!(
            detect_magic_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some("image/jpeg")
        );
        assert_eq!(detect_magic_image_mime(b"GIF89a...."), Some("image/gif"));
        assert_eq!(
            detect_magic_image_mime(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
            Some("image/webp")
        );
        assert_eq!(detect_magic_image_mime(b"%PDF-1.4"), None);
        assert_eq!(detect_magic_image_mime(b"GIF90a"), None);
    }

    #[test]
    fn resolve_mime_prefers_magic_then_extension_then_declared() {
        let png = b"\x89PNG\r\n\x1a\n";
        assert_eq!(
            resolve_mime(png, "report.html", Some("text/html")),
            "image/png"
        );
        assert_eq!(resolve_mime(b"hello", "doc.txt", None), "text/plain");
        assert_eq!(resolve_mime(b"", "no-ext", Some("audio/ogg")), "audio/ogg");
        assert_eq!(
            resolve_mime(b"", "no-ext", Some("application/octet-stream")),
            "application/octet-stream"
        );
        assert_eq!(
            resolve_mime(b"", "no-ext", None),
            "application/octet-stream"
        );
    }

    #[test]
    fn content_disposition_is_inline_only_for_safe_images() {
        assert!(content_disposition_header("image/png", "a.png").starts_with("inline;"));
        assert!(content_disposition_header("image/svg+xml", "a.svg").starts_with("attachment;"));
        assert!(content_disposition_header("text/html", "a.html").starts_with("attachment;"));
        assert!(
            content_disposition_header("image/png", "we\"ird\\name.png")
                .contains("we\\\"ird\\\\name.png")
        );
    }
}

#[cfg(test)]
mod api_tests {
    use std::sync::Arc;

    use super::*;
    use async_trait::async_trait;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tempfile::{TempDir, tempdir};
    use tower::ServiceExt;
    use zhermex_core::profile::HomeLayout;
    use zhermex_core::traits::{LlmEvent, LlmEventStream};

    const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDRfakeihdrdata";
    const BOUNDARY: &str = "zhermextestboundary";

    struct EchoProvider;

    #[async_trait]
    impl zhermex_core::traits::LlmProvider for EchoProvider {
        async fn stream_chat(
            &self,
            req: zhermex_core::traits::ChatRequest,
        ) -> zhermex_core::Result<LlmEventStream> {
            // Background auto-title call: echo the prompt back so the generated
            // title equals the placeholder and never overwrites it.
            if req.tools.is_empty() {
                let text = req
                    .messages
                    .last()
                    .and_then(|m| {
                        m.parts.iter().find_map(|p| match p {
                            ContentPart::Text { text } => Some(text.clone()),
                            _ => None,
                        })
                    })
                    .unwrap_or_default();
                return Ok(Box::pin(futures::stream::iter(vec![
                    Ok(LlmEvent::TextDelta { delta: text }),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("stop".to_string()),
                    }),
                ])));
            }
            Ok(Box::pin(futures::stream::iter(vec![
                Ok(LlmEvent::TextDelta {
                    delta: "ok".to_string(),
                }),
                Ok(LlmEvent::Done {
                    finish_reason: Some("stop".to_string()),
                }),
            ])))
        }
    }

    /// First call hangs until cancelled; later calls complete immediately
    /// (used to keep a run active while testing `queue: true`).
    struct HangThenDone {
        calls: std::sync::atomic::AtomicUsize,
    }

    #[async_trait]
    impl zhermex_core::traits::LlmProvider for HangThenDone {
        async fn stream_chat(
            &self,
            req: zhermex_core::traits::ChatRequest,
        ) -> zhermex_core::Result<LlmEventStream> {
            // Background auto-title call: echo the prompt so the generated
            // title equals the placeholder and never overwrites it.
            if req.tools.is_empty() {
                let text = req
                    .messages
                    .last()
                    .and_then(|m| {
                        m.parts.iter().find_map(|p| match p {
                            ContentPart::Text { text } => Some(text.clone()),
                            _ => None,
                        })
                    })
                    .unwrap_or_default();
                return Ok(Box::pin(futures::stream::iter(vec![
                    Ok(LlmEvent::TextDelta { delta: text }),
                    Ok(LlmEvent::Done {
                        finish_reason: Some("stop".to_string()),
                    }),
                ])));
            }
            let stream: LlmEventStream =
                if self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                    Box::pin(async_stream::stream! {
                        yield Ok(LlmEvent::TextDelta {
                            delta: "starting".to_string(),
                        });
                        // Hang forever: the run stays active until cancelled.
                        std::future::pending::<()>().await;
                    })
                } else {
                    Box::pin(futures::stream::iter(vec![
                        Ok(LlmEvent::TextDelta {
                            delta: "done".to_string(),
                        }),
                        Ok(LlmEvent::Done {
                            finish_reason: Some("stop".to_string()),
                        }),
                    ]))
                };
            Ok(stream)
        }
    }

    #[allow(dead_code)]
    async fn setup(
        provider: Option<Arc<dyn zhermex_core::traits::LlmProvider>>,
    ) -> (TempDir, axum::Router) {
        let (dir, app, _token) = setup_app_with_token(provider).await;
        (dir, app)
    }

    async fn setup_app_with_token(
        provider: Option<Arc<dyn zhermex_core::traits::LlmProvider>>,
    ) -> (TempDir, axum::Router, String) {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let mut state = crate::state::AppState::init(home).unwrap();
        if let Some(p) = provider {
            state = state.with_provider_override(p);
        }
        let app = crate::build_router(state);
        let token = setup_token(&app).await;
        (dir, app, token)
    }

    async fn setup_token(app: &axum::Router) -> String {
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/auth/setup")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"username":"raphael","password":"pw123456"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["token"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn multipart_body(
        filename: &str,
        content_type: &str,
        bytes: &[u8],
        session_id: Option<&str>,
    ) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
        if let Some(sid) = session_id {
            body.extend_from_slice(
                format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"session_id\"\r\n\r\n{sid}\r\n")
                    .as_bytes(),
            );
        }
        body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
        body
    }

    async fn upload(
        app: &axum::Router,
        token: &str,
        filename: &str,
        content_type: &str,
        bytes: &[u8],
        session_id: Option<&str>,
    ) -> axum::http::Response<axum::body::Body> {
        app.clone()
            .oneshot(
                Request::post("/api/v1/attachments")
                    .header("authorization", format!("Bearer {token}"))
                    .header(
                        "content-type",
                        format!("multipart/form-data; boundary={BOUNDARY}"),
                    )
                    .body(Body::from(multipart_body(
                        filename,
                        content_type,
                        bytes,
                        session_id,
                    )))
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    async fn upload_json(
        app: &axum::Router,
        token: &str,
        filename: &str,
        content_type: &str,
        bytes: &[u8],
        session_id: Option<&str>,
    ) -> (StatusCode, serde_json::Value) {
        let res = upload(app, token, filename, content_type, bytes, session_id).await;
        let status = res.status();
        let json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        (status, json)
    }

    fn uploads_dir_of(dir: &TempDir) -> std::path::PathBuf {
        dir.path().join("profiles/default/uploads")
    }

    fn disk_files(dir: &TempDir) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(uploads_dir_of(dir))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .filter(|n| !n.starts_with('.'))
            .collect();
        names.sort();
        names
    }

    async fn wait_run_done(app: &axum::Router, token: &str, session_id: &str) {
        for _ in 0..100 {
            let res = app
                .clone()
                .oneshot(
                    Request::get(format!("/api/v1/sessions/{session_id}"))
                        .header("authorization", format!("Bearer {token}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let detail: serde_json::Value = serde_json::from_slice(
                &axum::body::to_bytes(res.into_body(), usize::MAX)
                    .await
                    .unwrap(),
            )
            .unwrap();
            if detail["active_run"].is_null()
                && detail["runs"].as_array().is_some_and(|r| !r.is_empty())
            {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("run did not finish in time");
    }

    fn attachment_part(id: &str, filename: &str, mime: &str, size: u64) -> serde_json::Value {
        serde_json::json!({
            "type": "attachment",
            "id": id,
            "filename": filename,
            "mime_type": mime,
            "size_bytes": size
        })
    }

    async fn wait_run_active(app: &axum::Router, token: &str, session_id: &str) -> String {
        for _ in 0..100 {
            let res = app
                .clone()
                .oneshot(
                    Request::get(format!("/api/v1/sessions/{session_id}"))
                        .header("authorization", format!("Bearer {token}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let detail: serde_json::Value = serde_json::from_slice(
                &axum::body::to_bytes(res.into_body(), usize::MAX)
                    .await
                    .unwrap(),
            )
            .unwrap();
            if let Some(run_id) = detail["active_run"]["id"].as_str() {
                return run_id.to_string();
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        panic!("run never became active");
    }

    #[tokio::test]
    async fn upload_png_serves_inline_with_security_headers() {
        let (_dir, app, token) = setup_app_with_token(Some(Arc::new(EchoProvider))).await;
        let (status, body) =
            upload_json(&app, &token, "pixel.png", "image/png", PNG_BYTES, None).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(body["is_image"], true);
        assert_eq!(body["filename"], "pixel.png");
        assert_eq!(body["mime_type"], "image/png");
        assert_eq!(body["size_bytes"], PNG_BYTES.len() as u64);
        let id = body["id"].as_str().unwrap().to_string();
        assert_eq!(body["url"], format!("/api/v1/attachments/{id}"));
        // File written on disk under the uploads dir.
        assert_eq!(disk_files(&_dir), vec![id.clone()]);

        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/api/v1/attachments/{id}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()["content-type"], "image/png");
        assert_eq!(res.headers()["x-content-type-options"], "nosniff");
        assert_eq!(
            res.headers()["cache-control"],
            "private, max-age=31536000, immutable"
        );
        assert_eq!(
            res.headers()["content-disposition"],
            "inline; filename=\"pixel.png\""
        );
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&bytes[..], PNG_BYTES);
    }

    #[tokio::test]
    async fn upload_html_and_svg_are_never_inline() {
        let (_dir, app, token) = setup_app_with_token(None).await;

        let (status, body) =
            upload_json(&app, &token, "page.html", "text/html", b"<h1>hi</h1>", None).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(body["is_image"], false);
        let html_id = body["id"].as_str().unwrap().to_string();

        // SVG: magic sniff never matches, extension resolves to image/svg+xml,
        // which is NOT in the safe raster list.
        let (status, svg) =
            upload_json(&app, &token, "vector.svg", "image/svg+xml", b"<svg/>", None).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(svg["is_image"], false);
        let svg_id = svg["id"].as_str().unwrap().to_string();

        for (id, expected) in [
            (html_id, "attachment; filename=\"page.html\""),
            (svg_id, "attachment; filename=\"vector.svg\""),
        ] {
            let res = app
                .clone()
                .oneshot(
                    Request::get(format!("/api/v1/attachments/{id}"))
                        .header("authorization", format!("Bearer {token}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(res.headers()["x-content-type-options"], "nosniff");
            assert_eq!(res.headers()["content-disposition"], expected);
        }
    }

    #[tokio::test]
    async fn upload_over_limit_returns_413_and_leaves_no_file() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        let state = crate::state::AppState::init(home).unwrap();
        state.config.write().await.uploads.max_file_bytes = 8;
        let app = crate::build_router(state);
        let token = setup_token(&app).await;

        let payload = [PNG_BYTES, &[0u8; 100][..]].concat();
        let (status, body) =
            upload_json(&app, &token, "big.png", "image/png", &payload, None).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert!(body["error"].as_str().unwrap().contains("limit"));

        // No committed file and no leftover .part temp file.
        let leftovers: Vec<String> = std::fs::read_dir(uploads_dir_of(&dir))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert!(leftovers.is_empty(), "leftover files: {leftovers:?}");
    }

    #[tokio::test]
    async fn empty_upload_rejected() {
        let (_dir, app, token) = setup_app_with_token(None).await;
        let res = upload(&app, &token, "empty.png", "image/png", b"", None).await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn cross_profile_isolation_blocks_get_and_attach() {
        let (_dir, app, token) = setup_app_with_token(Some(Arc::new(EchoProvider))).await;

        // Second profile for the same user.
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/profiles")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"slug":"work","display_name":"Work"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);

        let (_, body) = upload_json(&app, &token, "secret.png", "image/png", PNG_BYTES, None).await;
        let id = body["id"].as_str().unwrap().to_string();

        // GET with ?profile=work -> the active profile's DB has no such row.
        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/api/v1/attachments/{id}?profile=work"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);

        // Attaching it in a work-profile session fails validation (400).
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/sessions?profile=work")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let sid = serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{sid}/messages?profile=work"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "parts": [attachment_part(&id, "secret.png", "image/png", PNG_BYTES.len() as u64)]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn delete_unattached_works_then_conflicts_once_linked() {
        let (dir, app, token) = setup_app_with_token(None).await;

        // Upload + session-side cleanup check first.
        let (_, body) = upload_json(&app, &token, "draft.txt", "text/plain", b"draft", None).await;
        let id = body["id"].as_str().unwrap().to_string();
        assert_eq!(disk_files(&dir), vec![id.clone()]);

        let res = app
            .clone()
            .oneshot(
                Request::delete(format!("/api/v1/attachments/{id}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        assert!(disk_files(&dir).is_empty());

        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/api/v1/attachments/{id}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);

        // Linked attachment: 409.
        let (_, body) = upload_json(&app, &token, "kept.txt", "text/plain", b"kept", None).await;
        let id2 = body["id"].as_str().unwrap().to_string();
        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/sessions")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let sid = serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        // Link through the message API: attachment-only send (EchoProvider) then
        // the run links the attachment to the committed user message.
        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{sid}/messages"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "parts": [attachment_part(&id2, "kept.txt", "text/plain", 4)]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);
        wait_run_done(&app, &token, &sid).await;

        let res = app
            .clone()
            .oneshot(
                Request::delete(format!("/api/v1/attachments/{id2}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn attachment_only_message_sets_title_from_filename() {
        let (_dir, app, token) = setup_app_with_token(Some(Arc::new(EchoProvider))).await;

        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/sessions")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let sid = serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        let (_, body) = upload_json(
            &app,
            &token,
            "quarterly-report.pdf",
            "application/pdf",
            b"%PDF-1.4 fake",
            Some(&sid),
        )
        .await;
        let id = body["id"].as_str().unwrap().to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{sid}/messages"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "parts": [attachment_part(&id, "quarterly-report.pdf", "application/pdf", 12)]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);
        wait_run_done(&app, &token, &sid).await;

        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/api/v1/sessions/{sid}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let detail: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(detail["session"]["title"], "quarterly-report.pdf");
    }

    #[tokio::test]
    async fn queued_message_links_attachment_to_session() {
        let (_dir, app, token) = setup_app_with_token(Some(Arc::new(HangThenDone {
            calls: std::sync::atomic::AtomicUsize::new(0),
        })))
        .await;

        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/sessions")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let sid = serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        // First message keeps a run active (provider hangs).
        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{sid}/messages"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"content":"long running task"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);
        let active_run_id = wait_run_active(&app, &token, &sid).await;

        let (_, body) = upload_json(
            &app,
            &token,
            "queued.txt",
            "text/plain",
            b"queued",
            Some(&sid),
        )
        .await;
        let id = body["id"].as_str().unwrap().to_string();

        let res = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/sessions/{sid}/messages"))
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "queue": true,
                            "parts": [attachment_part(&id, "queued.txt", "text/plain", 6)]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::ACCEPTED);
        let resp: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(resp["queued"], true);

        // The queue path linked the attachment to the session.
        let res = app
            .clone()
            .oneshot(
                Request::get(format!("/api/v1/sessions/{sid}/queue"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let queue: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(queue.as_array().unwrap().len(), 1);

        // Cleanup: cancel the hung run.
        let _ = app
            .clone()
            .oneshot(
                Request::post(format!("/api/v1/runs/{active_run_id}/cancel"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn deleting_session_removes_attachment_files_from_disk() {
        let (dir, app, token) = setup_app_with_token(None).await;

        let res = app
            .clone()
            .oneshot(
                Request::post("/api/v1/sessions")
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let sid = serde_json::from_slice::<serde_json::Value>(
            &axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();

        let (_, body) =
            upload_json(&app, &token, "gone.png", "image/png", PNG_BYTES, Some(&sid)).await;
        let id = body["id"].as_str().unwrap().to_string();
        assert_eq!(disk_files(&dir), vec![id.clone()]);

        let res = app
            .clone()
            .oneshot(
                Request::delete(format!("/api/v1/sessions/{sid}"))
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        assert!(
            disk_files(&dir).is_empty(),
            "attachment file must be removed"
        );
    }

    // ---- hydrate_messages_for_llm ----

    async fn hydr_setup() -> (TempDir, ProfileStore, ProfileLayout) {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        home.ensure_initialized().unwrap();
        let layout = home.profile("default").unwrap();
        let store = zhermex_storage::ProfileStore::open(&layout.state_db_path()).unwrap();
        (dir, store, layout)
    }

    async fn seed_attachment(
        store: &ProfileStore,
        layout: &ProfileLayout,
        id: &str,
        filename: &str,
        mime: &str,
        bytes: &[u8],
    ) -> Vec<ChatMessage> {
        std::fs::create_dir_all(layout.uploads_dir()).unwrap();
        let storage_name = format!("{id}.bin");
        std::fs::write(layout.uploads_dir().join(&storage_name), bytes).unwrap();
        store
            .insert_attachment(
                id,
                None,
                filename,
                mime,
                bytes.len() as u64,
                &storage_name,
                "h",
            )
            .unwrap();
        vec![ChatMessage {
            role: zhermex_core::traits::MessageRole::User,
            parts: vec![ContentPart::Attachment {
                id: id.to_string(),
                filename: filename.to_string(),
                mime_type: mime.to_string(),
                size_bytes: bytes.len() as u64,
            }],
        }]
    }

    #[tokio::test]
    async fn hydrate_png_with_vision_emits_data_url() {
        let (_dir, store, layout) = hydr_setup().await;
        let messages = seed_attachment(
            &store,
            &layout,
            "img-1",
            "pixel.png",
            "image/png",
            PNG_BYTES,
        )
        .await;
        let limits = UploadsConfig::default();

        for supports in [Some(true), None] {
            let out = hydrate_messages_for_llm(
                &store,
                &layout,
                messages.clone(),
                &limits,
                supports,
                false,
            )
            .await;
            assert_eq!(out[0].parts.len(), 2, "supports={supports:?}");
            match &out[0].parts[0] {
                ContentPart::Text { text } => {
                    assert!(text.contains("[Attached image: \"pixel.png\""), "{text}");
                    assert!(text.contains("saved at"), "{text}");
                }
                other => panic!("expected Text, got {other:?}"),
            }
            match &out[0].parts[1] {
                ContentPart::ImageUrl { url } => {
                    assert!(url.starts_with("data:image/png;base64,"), "{url}");
                }
                other => panic!("expected ImageUrl, got {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn hydrate_png_without_vision_mentions_vision_analyze_only_when_available() {
        let (_dir, store, layout) = hydr_setup().await;
        let messages = seed_attachment(
            &store,
            &layout,
            "img-2",
            "pixel.png",
            "image/png",
            PNG_BYTES,
        )
        .await;
        let limits = UploadsConfig::default();

        let out = hydrate_messages_for_llm(
            &store,
            &layout,
            messages.clone(),
            &limits,
            Some(false),
            true,
        )
        .await;
        assert_eq!(out[0].parts.len(), 1);
        match &out[0].parts[0] {
            ContentPart::Text { text } => {
                assert!(text.contains("vision_analyze tool"), "{text}");
                assert!(!text.contains("data:image"), "{text}");
            }
            other => panic!("expected Text, got {other:?}"),
        }

        let out =
            hydrate_messages_for_llm(&store, &layout, messages, &limits, Some(false), false).await;
        assert_eq!(out[0].parts.len(), 1);
        match &out[0].parts[0] {
            ContentPart::Text { text } => {
                assert!(
                    text.contains("does not support direct image input"),
                    "{text}"
                );
                assert!(!text.contains("vision_analyze"), "{text}");
            }
            other => panic!("expected Text, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn hydrate_small_utf8_text_is_inlined() {
        let (_dir, store, layout) = hydr_setup().await;
        let messages = seed_attachment(
            &store,
            &layout,
            "txt-1",
            "notes.txt",
            "text/plain",
            b"hello world",
        )
        .await;
        let limits = UploadsConfig::default();
        let out = hydrate_messages_for_llm(&store, &layout, messages, &limits, None, false).await;
        assert_eq!(out[0].parts.len(), 1);
        match &out[0].parts[0] {
            ContentPart::Text { text } => {
                assert!(text.contains("[Attached file: \"notes.txt\""), "{text}");
                assert!(text.contains("```\nhello world\n```"), "{text}");
            }
            other => panic!("expected Text, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn hydrate_large_or_binary_text_falls_back_to_path_reference() {
        let (_dir, store, layout) = hydr_setup().await;
        let limits = UploadsConfig {
            max_inline_text_bytes: 8,
            ..UploadsConfig::default()
        };

        // Larger than max_inline_text_bytes.
        let messages = seed_attachment(
            &store,
            &layout,
            "txt-2",
            "big.txt",
            "text/plain",
            &[b'x'; 64],
        )
        .await;
        let out = hydrate_messages_for_llm(&store, &layout, messages, &limits, None, false).await;
        match &out[0].parts[0] {
            ContentPart::Text { text } => {
                assert!(text.contains("Use read_file or shell tools"), "{text}");
                assert!(!text.contains("```"), "{text}");
            }
            other => panic!("expected Text, got {other:?}"),
        }

        // Binary content (NUL byte) within the inline limit.
        let messages = seed_attachment(
            &store,
            &layout,
            "bin-1",
            "blob.txt",
            "text/plain",
            b"hi\x00there",
        )
        .await;
        let out = hydrate_messages_for_llm(&store, &layout, messages, &limits, None, false).await;
        match &out[0].parts[0] {
            ContentPart::Text { text } => {
                assert!(text.contains("Use read_file or shell tools"), "{text}");
                assert!(!text.contains("```"), "{text}");
            }
            other => panic!("expected Text, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn hydrate_missing_disk_file_reports_unavailable() {
        let (_dir, store, layout) = hydr_setup().await;
        let limits = UploadsConfig::default();
        // Register the row without writing any file on disk.
        store
            .insert_attachment(
                "gone-1",
                None,
                "lost.txt",
                "text/plain",
                3,
                "gone-1.bin",
                "h",
            )
            .unwrap();
        let messages = vec![ChatMessage {
            role: zhermex_core::traits::MessageRole::User,
            parts: vec![ContentPart::Attachment {
                id: "gone-1".to_string(),
                filename: "lost.txt".to_string(),
                mime_type: "text/plain".to_string(),
                size_bytes: 3,
            }],
        }];
        let out = hydrate_messages_for_llm(&store, &layout, messages, &limits, None, false).await;
        match &out[0].parts[0] {
            ContentPart::Text { text } => {
                assert!(text.contains("no longer available on disk"), "{text}");
            }
            other => panic!("expected Text, got {other:?}"),
        }
    }

    // ---- assistant MEDIA: directives ----

    async fn media_setup() -> (TempDir, ProfileStore, ProfileLayout, String) {
        let (dir, store, layout) = hydr_setup().await;
        std::fs::create_dir_all(layout.workspace_dir()).unwrap();
        let session = store.create_session("test", "api").unwrap();
        (dir, store, layout, session.id)
    }

    #[tokio::test]
    async fn extract_media_imports_workspace_image_absolute_and_relative() {
        let (_dir, store, layout, sid) = media_setup().await;
        let img_path = layout.workspace_dir().join("chart.png");
        std::fs::write(&img_path, PNG_BYTES).unwrap();
        let limits = UploadsConfig::default();

        let raw = format!("Here is the chart:\nMEDIA:{}\nDone.", img_path.display());
        let extracted =
            extract_assistant_media_directives(&store, &layout, &sid, &raw, &limits).await;
        assert_eq!(extracted.attachments.len(), 1);
        assert_eq!(extracted.attachment_ids.len(), 1);
        assert!(!extracted.cleaned_text.contains("MEDIA:"));
        assert_eq!(extracted.cleaned_text, "Here is the chart:\nDone.");
        match &extracted.attachments[0] {
            ContentPart::Attachment {
                filename,
                mime_type,
                ..
            } => {
                assert_eq!(filename, "chart.png");
                assert_eq!(mime_type, "image/png");
            }
            other => panic!("expected attachment, got {other:?}"),
        }
        let id = &extracted.attachment_ids[0];
        assert!(store.get_attachment(id).unwrap().is_some());
        assert!(layout.uploads_dir().join(id).exists());

        // Relative paths resolve against the profile workspace dir.
        let extracted =
            extract_assistant_media_directives(&store, &layout, &sid, "MEDIA:chart.png", &limits)
                .await;
        assert_eq!(extracted.attachments.len(), 1);
        assert!(extracted.cleaned_text.is_empty());
    }

    #[tokio::test]
    async fn extract_media_imports_from_temp_dir() {
        let (_dir, store, layout, sid) = media_setup().await;
        let tmp = tempdir().unwrap();
        let path = tmp.path().join("note.txt");
        std::fs::write(&path, b"hello").unwrap();
        let limits = UploadsConfig::default();

        let raw = format!("MEDIA:{}", path.display());
        let extracted =
            extract_assistant_media_directives(&store, &layout, &sid, &raw, &limits).await;
        assert_eq!(extracted.attachments.len(), 1);
        match &extracted.attachments[0] {
            ContentPart::Attachment { mime_type, .. } => assert_eq!(mime_type, "text/plain"),
            other => panic!("expected attachment, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn extract_media_rejects_paths_outside_allowed_roots() {
        let (_dir, store, layout, sid) = media_setup().await;
        let allowed = tempdir().unwrap();
        let sibling = tempdir().unwrap();
        let allowed_file = allowed.path().join("ok.txt");
        std::fs::write(&allowed_file, b"ok").unwrap();
        let outside_file = sibling.path().join("nope.txt");
        std::fs::write(&outside_file, b"nope").unwrap();

        let roots = vec![
            std::fs::canonicalize(layout.workspace_dir()).unwrap(),
            std::fs::canonicalize(allowed.path()).unwrap(),
        ];
        let limits = UploadsConfig::default();

        let raw = format!("MEDIA:{}", outside_file.display());
        let extracted = extract_assistant_media_directives_with_roots(
            &store, &layout, &sid, &raw, &limits, &roots,
        )
        .await;
        assert!(extracted.attachments.is_empty());
        assert_eq!(extracted.cleaned_text, raw);

        let raw = format!("MEDIA:{}", allowed_file.display());
        let extracted = extract_assistant_media_directives_with_roots(
            &store, &layout, &sid, &raw, &limits, &roots,
        )
        .await;
        assert_eq!(extracted.attachments.len(), 1);
        assert!(extracted.cleaned_text.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn extract_media_rejects_symlink_escaping_allowed_roots() {
        let (_dir, store, layout, sid) = media_setup().await;
        let allowed = tempdir().unwrap();
        let link = allowed.path().join("escape.txt");
        std::os::unix::fs::symlink("/etc/hosts", &link).unwrap();

        let roots = vec![
            std::fs::canonicalize(layout.workspace_dir()).unwrap(),
            std::fs::canonicalize(allowed.path()).unwrap(),
        ];
        let limits = UploadsConfig::default();
        let raw = format!("MEDIA:{}", link.display());
        let extracted = extract_assistant_media_directives_with_roots(
            &store, &layout, &sid, &raw, &limits, &roots,
        )
        .await;
        assert!(extracted.attachments.is_empty());
        assert_eq!(extracted.cleaned_text, raw);
    }

    #[tokio::test]
    async fn extract_media_ignores_fenced_code_blocks() {
        let (_dir, store, layout, sid) = media_setup().await;
        let img = layout.workspace_dir().join("real.png");
        std::fs::write(&img, PNG_BYTES).unwrap();
        let limits = UploadsConfig::default();

        let raw = format!(
            "```\nMEDIA:{p}\n```\n~~~text\nMEDIA:{p}\n~~~\nMEDIA:{p}",
            p = img.display()
        );
        let extracted =
            extract_assistant_media_directives(&store, &layout, &sid, &raw, &limits).await;
        // Only the directive outside the fences is imported.
        assert_eq!(extracted.attachments.len(), 1);
        assert_eq!(extracted.cleaned_text.matches("MEDIA:").count(), 2);
    }

    #[tokio::test]
    async fn extract_media_accepts_quotes_backticks_and_spaces() {
        let (_dir, store, layout, sid) = media_setup().await;
        let spaced = layout.workspace_dir().join("with spaces.png");
        std::fs::write(&spaced, PNG_BYTES).unwrap();
        let plain = layout.workspace_dir().join("file.png");
        std::fs::write(&plain, PNG_BYTES).unwrap();
        let quoted = layout.workspace_dir().join("quote.png");
        std::fs::write(&quoted, PNG_BYTES).unwrap();
        let limits = UploadsConfig::default();

        let raw = format!(
            "MEDIA: \"{}\"\nMEDIA: `{}`\nMEDIA:'{}'",
            spaced.display(),
            plain.display(),
            quoted.display()
        );
        let extracted =
            extract_assistant_media_directives(&store, &layout, &sid, &raw, &limits).await;
        assert_eq!(extracted.attachments.len(), 3);
        assert!(extracted.cleaned_text.is_empty());
    }

    #[tokio::test]
    async fn extract_media_deduplicates_identical_paths() {
        let (_dir, store, layout, sid) = media_setup().await;
        let img = layout.workspace_dir().join("dup.png");
        std::fs::write(&img, PNG_BYTES).unwrap();
        let limits = UploadsConfig::default();

        let raw = format!("MEDIA:{p}\nMEDIA:{p}", p = img.display());
        let extracted =
            extract_assistant_media_directives(&store, &layout, &sid, &raw, &limits).await;
        assert_eq!(extracted.attachments.len(), 1);
        assert_eq!(extracted.attachment_ids.len(), 1);
        assert!(extracted.cleaned_text.is_empty());
    }

    #[tokio::test]
    async fn extract_media_keeps_line_when_missing_empty_or_too_large() {
        let (_dir, store, layout, sid) = media_setup().await;

        // Missing file.
        let missing = layout.workspace_dir().join("missing.png");
        let raw = format!("MEDIA:{}", missing.display());
        let extracted = extract_assistant_media_directives(
            &store,
            &layout,
            &sid,
            &raw,
            &UploadsConfig::default(),
        )
        .await;
        assert!(extracted.attachments.is_empty());
        assert_eq!(extracted.cleaned_text, raw);

        // Empty file.
        let empty = layout.workspace_dir().join("empty.png");
        std::fs::write(&empty, b"").unwrap();
        let raw = format!("MEDIA:{}", empty.display());
        let extracted = extract_assistant_media_directives(
            &store,
            &layout,
            &sid,
            &raw,
            &UploadsConfig::default(),
        )
        .await;
        assert!(extracted.attachments.is_empty());
        assert_eq!(extracted.cleaned_text, raw);

        // Larger than the per-file limit.
        let big = layout.workspace_dir().join("big.png");
        std::fs::write(&big, b"12345678").unwrap();
        let small_limits = UploadsConfig {
            max_file_bytes: 4,
            ..UploadsConfig::default()
        };
        let raw = format!("MEDIA:{}", big.display());
        let extracted =
            extract_assistant_media_directives(&store, &layout, &sid, &raw, &small_limits).await;
        assert!(extracted.attachments.is_empty());
        assert_eq!(extracted.cleaned_text, raw);
    }

    #[tokio::test]
    async fn extract_media_embeds_http_urls_and_ignores_unsafe_schemes() {
        let (_dir, store, layout, sid) = media_setup().await;
        let limits = UploadsConfig::default();
        let raw = concat!(
            "Briefing ready!\n",
            "MEDIA:https://news.raphael-catarino.fr/briefing/2026-12-15/#top\n",
            "MEDIA:https://news.raphael-catarino.fr/briefing/2026-12-15/#top\n",
            "MEDIA:http://user:secret@example.com/bad\n",
            "MEDIA:data:image/png;base64,AAAA\n",
            "MEDIA:javascript:alert(1)\n",
            "MEDIA:",
        );
        let extracted =
            extract_assistant_media_directives(&store, &layout, &sid, raw, &limits).await;
        assert_eq!(extracted.attachments.len(), 1);
        assert!(extracted.attachment_ids.is_empty());
        assert!(matches!(
            &extracted.attachments[0],
            ContentPart::EmbedUrl { url }
                if url == "https://news.raphael-catarino.fr/briefing/2026-12-15/#top"
        ));
        assert!(extracted.cleaned_text.contains("Briefing ready!"));
        assert!(
            !extracted
                .cleaned_text
                .contains("MEDIA:https://news.raphael-catarino.fr")
        );
        assert!(
            extracted
                .cleaned_text
                .contains("MEDIA:http://user:secret@example.com/bad")
        );
        assert!(
            extracted
                .cleaned_text
                .contains("MEDIA:data:image/png;base64,AAAA")
        );
        assert!(extracted.cleaned_text.contains("MEDIA:javascript:alert(1)"));
    }

    #[tokio::test]
    async fn hydrate_assistant_image_emits_short_marker_only() {
        let (_dir, store, layout) = hydr_setup().await;
        std::fs::create_dir_all(layout.uploads_dir()).unwrap();
        std::fs::write(layout.uploads_dir().join("a1.bin"), PNG_BYTES).unwrap();
        store
            .insert_attachment(
                "a1",
                None,
                "pixel.png",
                "image/png",
                PNG_BYTES.len() as u64,
                "a1.bin",
                "h",
            )
            .unwrap();

        let messages = vec![ChatMessage {
            role: zhermex_core::traits::MessageRole::Assistant,
            parts: vec![ContentPart::Attachment {
                id: "a1".to_string(),
                filename: "pixel.png".to_string(),
                mime_type: "image/png".to_string(),
                size_bytes: PNG_BYTES.len() as u64,
            }],
        }];
        let out = hydrate_messages_for_llm(
            &store,
            &layout,
            messages,
            &UploadsConfig::default(),
            Some(true),
            false,
        )
        .await;
        assert_eq!(out[0].parts.len(), 1);
        match &out[0].parts[0] {
            ContentPart::Text { text } => {
                assert_eq!(
                    text,
                    &format!(
                        "[Attached media: \"pixel.png\" (image/png, {} bytes)]",
                        PNG_BYTES.len()
                    )
                );
            }
            other => panic!("expected Text, got {other:?}"),
        }
    }
}
