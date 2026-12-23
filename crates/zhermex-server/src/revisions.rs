use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use zhermex_core::ZhermexError;
use zhermex_storage::{ContentRevisionMeta, ContentRevisionRecord};
use zhermex_tools::versioning::{
    RevisionOrigin, memory_snapshot_files, memory_target_str, parse_memory_target_str,
    restore_content_revision, skill_snapshot_files,
};

use crate::auth::AuthContext;
use crate::error::ApiError;
use crate::routes::request_id_of;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct ListRevisionsQuery {
    /// `memory` or `skill`.
    pub kind: String,
    /// Memory target (`memory` | `user` | `soul`) or full skill slug.
    pub target: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RevisionFileView {
    pub path: String,
    pub content: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RevisionDetailResponse {
    pub meta: ContentRevisionMeta,
    pub files: Vec<RevisionFileView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RevisionDiffFile {
    pub path: String,
    /// `added` | `removed` | `modified`.
    pub status: String,
    /// Unified-style line diff from the base (`-`) to the target (`+`).
    pub diff: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct DiffRevisionQuery {
    /// `current` (default: live file vs revision) or `previous` (previous revision vs this revision).
    pub compare: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RevisionDiffResponse {
    pub meta: ContentRevisionMeta,
    pub files: Vec<RevisionDiffFile>,
}

fn text_files(files: &[(String, Vec<u8>)]) -> Vec<RevisionFileView> {
    files
        .iter()
        .map(|(path, bytes)| RevisionFileView {
            path: path.clone(),
            content: String::from_utf8_lossy(bytes).to_string(),
        })
        .collect()
}

fn diff_lines(old: &str, new: &str) -> String {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let n = old_lines.len();
    let m = new_lines.len();
    // Guard against pathological O(n*m) memory on very large files.
    if n.saturating_mul(m) > 4_000_000 {
        let mut out = String::new();
        for line in &old_lines {
            out.push_str(&format!("-{line}\n"));
        }
        for line in &new_lines {
            out.push_str(&format!("+{line}\n"));
        }
        return out;
    }
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if old_lines[i] == new_lines[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut out = String::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if old_lines[i] == new_lines[j] {
            out.push_str(&format!(" {}\n", old_lines[i]));
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            out.push_str(&format!("-{}\n", old_lines[i]));
            i += 1;
        } else {
            out.push_str(&format!("+{}\n", new_lines[j]));
            j += 1;
        }
    }
    while i < n {
        out.push_str(&format!("-{}\n", old_lines[i]));
        i += 1;
    }
    while j < m {
        out.push_str(&format!("+{}\n", new_lines[j]));
        j += 1;
    }
    out
}

fn current_files(
    layout: &zhermex_core::profile::ProfileLayout,
    record: &ContentRevisionRecord,
) -> zhermex_core::Result<Vec<(String, Vec<u8>)>> {
    match record.meta.kind.as_str() {
        "memory" => {
            let target = parse_memory_target_str(&record.meta.target)?;
            memory_snapshot_files(layout, target)
        }
        "skill" => skill_snapshot_files(layout, &record.meta.target),
        other => Err(ZhermexError::Validation(format!(
            "unknown revision kind '{other}'"
        ))),
    }
}

fn canonical_list_query(query: &ListRevisionsQuery) -> Result<(String, String), ApiError> {
    match query.kind.as_str() {
        "memory" => {
            let target = parse_memory_target_str(query.target.trim())?;
            Ok(("memory".to_string(), memory_target_str(target).to_string()))
        }
        "skill" => {
            let target = query.target.trim();
            if target.is_empty() {
                return Err(ApiError(ZhermexError::Validation(
                    "target must be a skill slug".to_string(),
                )));
            }
            Ok(("skill".to_string(), target.to_string()))
        }
        _ => Err(ApiError(ZhermexError::Validation(
            "kind must be 'memory' or 'skill'".to_string(),
        ))),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/revisions",
    params(
        ("kind" = String, Query, description = "memory | skill"),
        ("target" = String, Query, description = "memory | user | soul or skill slug")
    ),
    responses((status = 200, body = Vec<ContentRevisionMeta>))
)]
pub async fn list_revisions(
    State(state): State<AppState>,
    auth: AuthContext,
    Query(query): Query<ListRevisionsQuery>,
) -> Result<Json<Vec<ContentRevisionMeta>>, ApiError> {
    let (kind, target) = canonical_list_query(&query)?;
    let store = state.profile_store(&auth.active_profile.slug).await?;
    Ok(Json(store.list_content_revisions(&kind, &target)?))
}

#[derive(Debug, Deserialize)]
pub struct ListRevisionTargetsQuery {
    pub kind: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/revision-targets",
    params(("kind" = String, Query, description = "memory | skill")),
    responses((status = 200, body = Vec<String>))
)]
pub async fn list_revision_targets(
    State(state): State<AppState>,
    auth: AuthContext,
    Query(query): Query<ListRevisionTargetsQuery>,
) -> Result<Json<Vec<String>>, ApiError> {
    if !matches!(query.kind.as_str(), "memory" | "skill") {
        return Err(ApiError(ZhermexError::Validation(
            "kind must be 'memory' or 'skill'".to_string(),
        )));
    }
    let store = state.profile_store(&auth.active_profile.slug).await?;
    Ok(Json(store.list_content_revision_targets(&query.kind)?))
}

#[utoipa::path(
    get,
    path = "/api/v1/revisions/{id}",
    params(("id" = String, Path, description = "Revision id")),
    responses(
        (status = 200, body = RevisionDetailResponse),
        (status = 404, body = crate::error::ErrorBody)
    )
)]
pub async fn get_revision(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<Json<RevisionDetailResponse>, ApiError> {
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let record = store
        .get_content_revision(&id)?
        .ok_or_else(|| ApiError(ZhermexError::NotFound(format!("revision '{id}' not found"))))?;
    Ok(Json(RevisionDetailResponse {
        files: text_files(&record.files),
        meta: record.meta,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/revisions/{id}/diff",
    params(
        ("id" = String, Path, description = "Revision id"),
        ("compare" = Option<String>, Query, description = "Diff base: 'current' (default, live file vs revision) or 'previous' (previous revision vs this revision)")
    ),
    responses(
        (status = 200, body = RevisionDiffResponse),
        (status = 404, body = crate::error::ErrorBody)
    )
)]
pub async fn diff_revision(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
    Query(query): Query<DiffRevisionQuery>,
) -> Result<Json<RevisionDiffResponse>, ApiError> {
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let record = store
        .get_content_revision(&id)?
        .ok_or_else(|| ApiError(ZhermexError::NotFound(format!("revision '{id}' not found"))))?;
    let layout = state.home.profile(&auth.active_profile.slug)?;

    let (old_files, new_files) = match query.compare.as_deref().unwrap_or("current") {
        "current" => (current_files(&layout, &record)?, record.files.clone()),
        "previous" => {
            if record.meta.action == "deleted" {
                (record.files.clone(), Vec::new())
            } else {
                let prev = store
                    .get_previous_content_revision(&record.meta)?
                    .map(|r| r.files)
                    .unwrap_or_default();
                (prev, record.files.clone())
            }
        }
        other => {
            return Err(ApiError(ZhermexError::Validation(format!(
                "invalid compare mode '{other}': expected 'current' or 'previous'"
            ))));
        }
    };

    let old_map: BTreeMap<String, Vec<u8>> = old_files.into_iter().collect();
    let new_map: BTreeMap<String, Vec<u8>> = new_files.into_iter().collect();
    let paths: std::collections::BTreeSet<String> =
        old_map.keys().chain(new_map.keys()).cloned().collect();

    let mut files = Vec::new();
    for path in paths {
        let old = old_map.get(&path).map(|b| String::from_utf8_lossy(b));
        let new = new_map.get(&path).map(|b| String::from_utf8_lossy(b));
        let old_str = old.as_deref().unwrap_or("");
        let new_str = new.as_deref().unwrap_or("");
        if old_str == new_str {
            continue;
        }
        let status = match (old.is_some(), new.is_some()) {
            (false, true) => "added",
            (true, false) => "removed",
            _ => "modified",
        };
        files.push(RevisionDiffFile {
            path,
            status: status.to_string(),
            diff: diff_lines(old_str, new_str),
        });
    }

    Ok(Json(RevisionDiffResponse {
        meta: record.meta,
        files,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/revisions/{id}/restore",
    params(("id" = String, Path, description = "Revision id")),
    responses(
        (status = 200, body = RevisionDetailResponse),
        (status = 404, body = crate::error::ErrorBody)
    )
)]
pub async fn restore_revision(
    State(state): State<AppState>,
    auth: AuthContext,
    Path(id): Path<String>,
) -> Result<Json<RevisionDetailResponse>, ApiError> {
    let req_id = request_id_of(&auth);
    let store = state.profile_store(&auth.active_profile.slug).await?;
    let record = store
        .get_content_revision(&id)?
        .ok_or_else(|| ApiError(ZhermexError::NotFound(format!("revision '{id}' not found"))))?;
    let layout = state.home.profile(&auth.active_profile.slug)?;
    let meta = restore_content_revision(&store, &layout, &record, &RevisionOrigin::restore())?;
    tracing::info!(
        event = "revision.restored",
        request_id = %req_id,
        profile = %auth.active_profile.slug,
        user_id = %auth.user.id,
        revision_id = %id,
        new_revision_id = %meta.id,
        kind = %meta.kind,
        target = %meta.target,
        "revision.restored"
    );
    Ok(Json(RevisionDetailResponse {
        meta,
        files: text_files(&record.files),
    }))
}
