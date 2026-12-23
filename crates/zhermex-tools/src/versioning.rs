use std::path::{Component, Path};

use zhermex_core::profile::ProfileLayout;
use zhermex_core::traits::{MemoryTarget, ToolContext};
use zhermex_core::{Result, ZhermexError};
use zhermex_storage::{ContentRevisionInput, ContentRevisionMeta, ProfileStore};

use crate::skills::{SKILL_WRITE_LOCK, validate_skill_content, validate_skill_slug};

/// Relative file path and raw bytes captured for a content revision snapshot.
pub type SnapshotFiles = Vec<(String, Vec<u8>)>;

/// Origin metadata attached to every memory/skill revision.
#[derive(Debug, Clone)]
pub struct RevisionOrigin {
    pub actor: String,
    pub source: String,
    pub session_id: Option<String>,
    pub run_id: Option<String>,
}

impl RevisionOrigin {
    pub fn api() -> Self {
        Self {
            actor: "api".to_string(),
            source: "manual".to_string(),
            session_id: None,
            run_id: None,
        }
    }

    pub fn tool(source: &str, ctx: &ToolContext) -> Self {
        Self {
            actor: "tool".to_string(),
            source: source.to_string(),
            session_id: ctx.session_id.clone(),
            run_id: ctx.run_id.clone(),
        }
    }

    pub fn restore() -> Self {
        Self {
            actor: "restore".to_string(),
            source: "restore".to_string(),
            session_id: None,
            run_id: None,
        }
    }
}

pub fn memory_target_str(target: MemoryTarget) -> &'static str {
    match target {
        MemoryTarget::Memory => "memory",
        MemoryTarget::User => "user",
        MemoryTarget::Soul => "soul",
    }
}

pub fn parse_memory_target_str(raw: &str) -> Result<MemoryTarget> {
    match raw {
        "memory" => Ok(MemoryTarget::Memory),
        "user" => Ok(MemoryTarget::User),
        "soul" => Ok(MemoryTarget::Soul),
        other => Err(ZhermexError::Validation(format!(
            "invalid memory target '{other}'"
        ))),
    }
}

pub fn memory_file_name(target: MemoryTarget) -> &'static str {
    match target {
        MemoryTarget::Memory => "MEMORY.md",
        MemoryTarget::User => "USER.md",
        MemoryTarget::Soul => "SOUL.md",
    }
}

pub fn memory_path(layout: &ProfileLayout, target: MemoryTarget) -> std::path::PathBuf {
    match target {
        MemoryTarget::Memory => layout.memory_path(),
        MemoryTarget::User => layout.user_path(),
        MemoryTarget::Soul => layout.soul_path(),
    }
}

pub fn memory_snapshot_files(
    layout: &ProfileLayout,
    target: MemoryTarget,
) -> Result<Vec<(String, Vec<u8>)>> {
    let path = memory_path(layout, target);
    let bytes = if path.is_file() {
        std::fs::read(&path)?
    } else {
        Vec::new()
    };
    Ok(vec![(memory_file_name(target).to_string(), bytes)])
}

pub fn skill_snapshot_files(layout: &ProfileLayout, slug: &str) -> Result<Vec<(String, Vec<u8>)>> {
    validate_skill_slug(slug)?;
    let dir = layout.skills_dir().join(slug);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    collect_files(&dir, &dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| ZhermexError::Io(std::io::Error::other(e.to_string())))?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            out.push((rel_str, std::fs::read(&path)?));
        }
    }
    Ok(())
}

/// Captures an existing unversioned memory file before its first edit so the
/// pre-edit content is preserved as a baseline revision once the write succeeds.
pub fn capture_memory_baseline(
    store: &ProfileStore,
    layout: &ProfileLayout,
    target: MemoryTarget,
) -> Result<Option<SnapshotFiles>> {
    let target_str = memory_target_str(target);
    if store.has_content_revisions("memory", target_str)? {
        return Ok(None);
    }
    let path = memory_path(layout, target);
    if !path.is_file() {
        return Ok(None);
    }
    let bytes = std::fs::read(&path)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    Ok(Some(vec![(memory_file_name(target).to_string(), bytes)]))
}

pub fn record_memory_baseline(
    store: &ProfileStore,
    target: MemoryTarget,
    files: SnapshotFiles,
) -> Result<ContentRevisionMeta> {
    store.record_content_revision(ContentRevisionInput {
        kind: "memory".to_string(),
        target: memory_target_str(target).to_string(),
        action: "created".to_string(),
        actor: "api".to_string(),
        source: "manual".to_string(),
        session_id: None,
        run_id: None,
        files,
    })
}

/// Captures an existing unversioned skill before its first tracked edit.
pub fn capture_skill_baseline(
    store: &ProfileStore,
    layout: &ProfileLayout,
    slug: &str,
) -> Result<Option<SnapshotFiles>> {
    if store.has_content_revisions("skill", slug)? {
        return Ok(None);
    }
    let files = skill_snapshot_files(layout, slug)?;
    if files.is_empty() {
        return Ok(None);
    }
    Ok(Some(files))
}

pub fn record_skill_baseline(
    store: &ProfileStore,
    slug: &str,
    files: SnapshotFiles,
) -> Result<ContentRevisionMeta> {
    store.record_content_revision(ContentRevisionInput {
        kind: "skill".to_string(),
        target: slug.to_string(),
        action: "created".to_string(),
        actor: "api".to_string(),
        source: "manual".to_string(),
        session_id: None,
        run_id: None,
        files,
    })
}

pub fn record_memory_revision(
    store: &ProfileStore,
    layout: &ProfileLayout,
    target: MemoryTarget,
    action: &str,
    origin: &RevisionOrigin,
) -> Result<ContentRevisionMeta> {
    let files = memory_snapshot_files(layout, target)?;
    store.record_content_revision(ContentRevisionInput {
        kind: "memory".to_string(),
        target: memory_target_str(target).to_string(),
        action: action.to_string(),
        actor: origin.actor.clone(),
        source: origin.source.clone(),
        session_id: origin.session_id.clone(),
        run_id: origin.run_id.clone(),
        files,
    })
}

pub fn record_skill_revision(
    store: &ProfileStore,
    layout: &ProfileLayout,
    slug: &str,
    action: &str,
    origin: &RevisionOrigin,
) -> Result<ContentRevisionMeta> {
    let files = skill_snapshot_files(layout, slug)?;
    store.record_content_revision(ContentRevisionInput {
        kind: "skill".to_string(),
        target: slug.to_string(),
        action: action.to_string(),
        actor: origin.actor.clone(),
        source: origin.source.clone(),
        session_id: origin.session_id.clone(),
        run_id: origin.run_id.clone(),
        files,
    })
}

/// Restores a memory or skill revision into the live files and records the
/// restored state as a new revision (old revisions are never deleted).
pub fn restore_content_revision(
    store: &ProfileStore,
    layout: &ProfileLayout,
    record: &zhermex_storage::ContentRevisionRecord,
    origin: &RevisionOrigin,
) -> Result<ContentRevisionMeta> {
    match record.meta.kind.as_str() {
        "memory" => restore_memory(store, layout, record, origin),
        "skill" => restore_skill(store, layout, record, origin),
        other => Err(ZhermexError::Validation(format!(
            "cannot restore unknown revision kind '{other}'"
        ))),
    }
}

fn restore_memory(
    store: &ProfileStore,
    layout: &ProfileLayout,
    record: &zhermex_storage::ContentRevisionRecord,
    origin: &RevisionOrigin,
) -> Result<ContentRevisionMeta> {
    let target = parse_memory_target_str(&record.meta.target)?;
    let Some((_, bytes)) = record.files.first() else {
        return Err(ZhermexError::Validation(
            "revision snapshot has no memory content".to_string(),
        ));
    };
    let path = memory_path(layout, target);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("md.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, &path)?;
    store.record_content_revision(ContentRevisionInput {
        kind: "memory".to_string(),
        target: memory_target_str(target).to_string(),
        action: "restored".to_string(),
        actor: origin.actor.clone(),
        source: origin.source.clone(),
        session_id: origin.session_id.clone(),
        run_id: origin.run_id.clone(),
        files: record.files.clone(),
    })
}

fn validate_relative_skill_path(path: &str) -> Result<()> {
    if path.is_empty() || path.contains('\\') {
        return Err(ZhermexError::Validation(
            "invalid skill file path in revision".to_string(),
        ));
    }
    let path = Path::new(path);
    if path.is_absolute()
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(ZhermexError::Validation(
            "invalid skill file path in revision".to_string(),
        ));
    }
    Ok(())
}

fn restore_skill(
    store: &ProfileStore,
    layout: &ProfileLayout,
    record: &zhermex_storage::ContentRevisionRecord,
    origin: &RevisionOrigin,
) -> Result<ContentRevisionMeta> {
    let slug = &record.meta.target;
    validate_skill_slug(slug)?;
    let skill_md = record
        .files
        .iter()
        .find(|(path, _)| path == "SKILL.md")
        .ok_or_else(|| {
            ZhermexError::Validation("revision snapshot has no SKILL.md to restore".to_string())
        })?;
    let skill_md_text = std::str::from_utf8(&skill_md.1)
        .map_err(|_| ZhermexError::Validation("SKILL.md is not valid UTF-8".to_string()))?;
    validate_skill_content(skill_md_text)?;
    for (path, _) in &record.files {
        validate_relative_skill_path(path)?;
    }

    let _guard = SKILL_WRITE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let dir = layout.skills_dir().join(slug);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    for (rel, bytes) in &record.files {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, bytes)?;
    }
    drop(_guard);

    store.record_content_revision(ContentRevisionInput {
        kind: "skill".to_string(),
        target: slug.clone(),
        action: "restored".to_string(),
        actor: origin.actor.clone(),
        source: origin.source.clone(),
        session_id: origin.session_id.clone(),
        run_id: origin.run_id.clone(),
        files: record.files.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zhermex_core::profile::HomeLayout;

    fn setup() -> (tempfile::TempDir, ProfileLayout, ProfileStore) {
        let dir = tempfile::tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        home.ensure_initialized().unwrap();
        let layout = home.profile("default").unwrap();
        layout.ensure_initialized().unwrap();
        let store = ProfileStore::open(&layout.state_db_path()).unwrap();
        (dir, layout, store)
    }

    #[test]
    fn memory_restore_rewrites_file_and_adds_revision() {
        let (_dir, layout, store) = setup();
        let v1 = "# Memory\n\nfirst\n";
        let v2 = "# Memory\n\nsecond\n";
        std::fs::write(layout.memory_path(), v1).unwrap();
        let first = record_memory_revision(
            &store,
            &layout,
            MemoryTarget::Memory,
            "updated",
            &RevisionOrigin::api(),
        )
        .unwrap();
        std::fs::write(layout.memory_path(), v2).unwrap();
        record_memory_revision(
            &store,
            &layout,
            MemoryTarget::Memory,
            "updated",
            &RevisionOrigin::api(),
        )
        .unwrap();

        let record = store.get_content_revision(&first.id).unwrap().unwrap();
        let restored =
            restore_content_revision(&store, &layout, &record, &RevisionOrigin::restore()).unwrap();
        assert_eq!(restored.action, "restored");
        assert_eq!(restored.source, "restore");
        assert_eq!(std::fs::read_to_string(layout.memory_path()).unwrap(), v1);
        let list = store.list_content_revisions("memory", "memory").unwrap();
        assert_eq!(list.len(), 3);
    }

    #[test]
    fn deleted_skill_and_companion_files_can_be_restored() {
        let (_dir, layout, store) = setup();
        let skill_md = "---\nname: Deploy\ndescription: Deploy app\n---\n# Steps\n";
        std::fs::create_dir_all(layout.skills_dir().join("devops/deploy/scripts")).unwrap();
        std::fs::write(layout.skills_dir().join("devops/deploy/SKILL.md"), skill_md).unwrap();
        std::fs::write(
            layout.skills_dir().join("devops/deploy/scripts/run.sh"),
            "#!/bin/sh\necho ok\n",
        )
        .unwrap();
        crate::skills::delete_skill(&layout, &store, "devops/deploy", &RevisionOrigin::api())
            .unwrap();
        assert!(!layout.skills_dir().join("devops/deploy").exists());

        let revisions = store
            .list_content_revisions("skill", "devops/deploy")
            .unwrap();
        assert_eq!(revisions.len(), 1);
        assert_eq!(revisions[0].action, "deleted");
        let deleted = store
            .get_content_revision(&revisions[0].id)
            .unwrap()
            .unwrap();
        assert_eq!(deleted.files.len(), 2);
        restore_content_revision(&store, &layout, &deleted, &RevisionOrigin::restore()).unwrap();

        assert_eq!(
            std::fs::read_to_string(layout.skills_dir().join("devops/deploy/SKILL.md")).unwrap(),
            skill_md
        );
        assert_eq!(
            std::fs::read_to_string(layout.skills_dir().join("devops/deploy/scripts/run.sh"))
                .unwrap(),
            "#!/bin/sh\necho ok\n"
        );
    }
}
