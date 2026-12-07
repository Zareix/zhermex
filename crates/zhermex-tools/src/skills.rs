use std::path::Path;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;
use zhermex_core::context::discover_skills;
use zhermex_core::profile::{ProfileLayout, validate_slug};
use zhermex_core::traits::{Tool, ToolContext, ToolDefinition, ToolOutput};
use zhermex_core::{Result, ZhermexError};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SkillInfo {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub category: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SkillDetail {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub category: Option<String>,
    pub content: String,
    pub files: Vec<String>,
}

pub fn list_skills(layout: &ProfileLayout) -> Vec<SkillInfo> {
    discover_skills(&layout.skills_dir())
        .into_iter()
        .map(|s| SkillInfo {
            slug: s.slug,
            name: s.name,
            description: s.description,
            category: s.category,
        })
        .collect()
}

/// Allows either a flat slug (`nixos-ops`) or a category path (`devops/dockstack-api`).
/// Each segment must satisfy [`validate_slug`], which also rejects `.` / `..` traversal.
fn validate_skill_slug(slug: &str) -> Result<()> {
    if slug.is_empty() || slug.len() > 256 {
        return Err(ZhermexError::Validation(
            "skill slug must be between 1 and 256 characters".to_string(),
        ));
    }
    for segment in slug.split('/') {
        validate_slug(segment)?;
    }
    Ok(())
}

/// Resolves a short skill name to its full slug when unambiguous (`our-home` ->
/// `productivity/our-home`). An exact slug always wins over a nested match.
fn resolve_skill_slug(layout: &ProfileLayout, slug: &str) -> Result<Option<String>> {
    validate_skill_slug(slug)?;
    let skills = discover_skills(&layout.skills_dir());
    if skills.iter().any(|s| s.slug == slug) {
        return Ok(Some(slug.to_string()));
    }
    if slug.contains('/') {
        return Ok(None);
    }

    let mut matches = skills
        .iter()
        .filter(|s| s.slug.rsplit('/').next() == Some(slug));
    match (matches.next(), matches.next()) {
        (Some(first), None) => Ok(Some(first.slug.clone())),
        (Some(first), Some(second)) => Err(ZhermexError::Validation(format!(
            "skill '{slug}' is ambiguous: use '{}' or '{}'",
            first.slug, second.slug
        ))),
        _ => Ok(None),
    }
}

/// Whether a skill with this slug (or a unique short name) already exists,
/// so callers can distinguish `skill.created` from `skill.updated`.
pub fn skill_exists(layout: &ProfileLayout, slug: &str) -> Result<bool> {
    Ok(resolve_skill_slug(layout, slug)?.is_some())
}

pub fn read_skill_detail(layout: &ProfileLayout, slug: &str) -> Result<SkillDetail> {
    let slug = resolve_skill_slug(layout, slug)?
        .ok_or_else(|| ZhermexError::NotFound(format!("skill '{slug}' not found")))?;
    let dir = layout.skills_dir().join(&slug);
    let skill_md = dir.join("SKILL.md");
    if !skill_md.is_file() {
        return Err(ZhermexError::NotFound(format!("skill '{slug}' not found")));
    }

    let content = std::fs::read_to_string(&skill_md)?;
    let summary = discover_skills(&layout.skills_dir())
        .into_iter()
        .find(|s| s.slug == slug);
    let (name, description, category) = match summary {
        Some(s) => (s.name, s.description, s.category),
        None => (slug.clone(), String::new(), None),
    };

    let mut files = Vec::new();
    collect_relative_files(&dir, &dir, &mut files);
    files.sort();

    Ok(SkillDetail {
        slug,
        name,
        description,
        category,
        content,
        files,
    })
}

pub fn write_skill_content(
    layout: &ProfileLayout,
    slug: &str,
    content: &str,
) -> Result<SkillDetail> {
    // Update an existing nested skill addressed by its short name; otherwise create as given.
    let slug = resolve_skill_slug(layout, slug)?.unwrap_or_else(|| slug.to_string());
    let dir = layout.skills_dir().join(&slug);
    std::fs::create_dir_all(&dir)?;
    let skill_md = dir.join("SKILL.md");
    let tmp = dir.join("SKILL.md.tmp");
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, &skill_md)?;
    read_skill_detail(layout, &slug)
}

pub fn delete_skill(layout: &ProfileLayout, slug: &str) -> Result<bool> {
    let Some(slug) = resolve_skill_slug(layout, slug)? else {
        return Ok(false);
    };
    let dir = layout.skills_dir().join(&slug);
    if !dir.exists() {
        return Ok(false);
    }
    std::fs::remove_dir_all(dir)?;
    Ok(true)
}

fn collect_relative_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_relative_files(root, &path, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.to_string_lossy().to_string());
        }
    }
}

pub struct SkillViewTool {
    layout: ProfileLayout,
}

impl SkillViewTool {
    pub fn new(layout: ProfileLayout) -> Self {
        Self { layout }
    }
}

#[derive(Deserialize)]
struct SkillViewArgs {
    name: Option<String>,
    file: Option<String>,
}

#[async_trait]
impl Tool for SkillViewTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "skill_view".to_string(),
            description: "List all available skills or load a specific skill's SKILL.md (or supporting file) on demand.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Skill slug to view, optionally category-prefixed (e.g. 'devops/dockstack-api') or a unique short name; omit to list all skills" },
                    "file": { "type": "string", "description": "Optional relative file inside the skill directory (default SKILL.md)" }
                }
            }),
        }
    }

    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: SkillViewArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid skill_view args: {e}")))?;

        let Some(slug) = parsed
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            let skills = list_skills(&self.layout);
            if skills.is_empty() {
                return Ok(ToolOutput {
                    content: "No skills installed yet.".to_string(),
                    is_error: false,
                });
            }
            let text = skills
                .iter()
                .map(|s| format!("- `{}` ({}): {}", s.slug, s.name, s.description))
                .collect::<Vec<_>>()
                .join("\n");
            return Ok(ToolOutput {
                content: text,
                is_error: false,
            });
        };

        if let Some(rel) = parsed
            .file
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if rel.contains("..") || Path::new(rel).is_absolute() {
                return Ok(ToolOutput {
                    content: "Invalid relative skill file path.".to_string(),
                    is_error: true,
                });
            }
            let resolved = resolve_skill_slug(&self.layout, slug)?
                .ok_or_else(|| ZhermexError::NotFound(format!("skill '{slug}' not found")))?;
            let full = self.layout.skills_dir().join(resolved).join(rel);
            return match std::fs::read_to_string(&full) {
                Ok(c) => Ok(ToolOutput {
                    content: c,
                    is_error: false,
                }),
                Err(e) => Ok(ToolOutput {
                    content: format!("Error reading skill file {rel}: {e}"),
                    is_error: true,
                }),
            };
        }

        match read_skill_detail(&self.layout, slug) {
            Ok(detail) => Ok(ToolOutput {
                content: format!(
                    "Skill: {} (files: {})\n\n{}",
                    detail.slug,
                    detail.files.join(", "),
                    detail.content
                ),
                is_error: false,
            }),
            Err(e) => Ok(ToolOutput {
                content: e.to_string(),
                is_error: true,
            }),
        }
    }
}

pub struct SkillManageTool {
    layout: ProfileLayout,
}

impl SkillManageTool {
    pub fn new(layout: ProfileLayout) -> Self {
        Self { layout }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum SkillAction {
    Create,
    Update,
    Patch,
    Delete,
}

#[derive(Deserialize)]
struct SkillManageArgs {
    action: SkillAction,
    name: String,
    description: Option<String>,
    content: Option<String>,
    old_text: Option<String>,
}

#[async_trait]
impl Tool for SkillManageTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "skill_manage".to_string(),
            description:
                "Create, update, patch, or delete a reusable agentskills.io SKILL.md skill."
                    .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["create", "update", "patch", "delete"] },
                    "name": { "type": "string", "description": "Skill slug (lowercase letters, digits, '-' and '_'), optionally category-prefixed with '/' (e.g. 'devops/dockstack-api')" },
                    "description": { "type": "string", "description": "Short description for YAML frontmatter (used on create if content lacks frontmatter)" },
                    "content": { "type": "string", "description": "Full SKILL.md content (or replacement text for patch)" },
                    "old_text": { "type": "string", "description": "Exact existing text when action='patch'" }
                },
                "required": ["action", "name"]
            }),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: SkillManageArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid skill_manage args: {e}")))?;
        let slug = parsed.name.trim();
        let req_id = ctx.request_id.as_deref().unwrap_or("-");
        let run_id = ctx.run_id.as_deref().unwrap_or("-");
        let session_id = ctx.session_id.as_deref().unwrap_or("-");
        let user_id = ctx.user_id.as_deref().unwrap_or("-");

        let res = match parsed.action {
            SkillAction::Create | SkillAction::Update => {
                let body = parsed.content.unwrap_or_default();
                if body.trim().is_empty() {
                    return Ok(ToolOutput {
                        content: "content is required for create/update".to_string(),
                        is_error: true,
                    });
                }
                let final_md = if body.trim_start().starts_with("---") {
                    body
                } else {
                    let desc = parsed.description.unwrap_or_default();
                    let name = slug.rsplit('/').next().unwrap_or(slug);
                    #[derive(serde::Serialize)]
                    struct FrontMatter<'a> {
                        name: &'a str,
                        description: &'a str,
                    }
                    let front = match serde_yaml_ng::to_string(&FrontMatter {
                        name,
                        description: &desc,
                    }) {
                        Ok(y) => y,
                        Err(e) => {
                            return Ok(ToolOutput {
                                content: format!("Failed to serialize skill frontmatter: {e}"),
                                is_error: true,
                            });
                        }
                    };
                    format!("---\n{front}---\n\n{body}")
                };
                let existed = skill_exists(&self.layout, slug).unwrap_or(false);
                match write_skill_content(&self.layout, slug, &final_md) {
                    Ok(d) => {
                        let event_name = if existed {
                            "skill.updated"
                        } else {
                            "skill.created"
                        };
                        tracing::info!(
                            event = event_name,
                            request_id = %req_id,
                            run_id = %run_id,
                            session_id = %session_id,
                            profile = %ctx.profile_slug,
                            user_id = %user_id,
                            skill_slug = %d.slug,
                            actor = "tool",
                            "{event_name}"
                        );
                        Ok(format!(
                            "Saved skill '{}' ({} bytes).",
                            d.slug,
                            d.content.len()
                        ))
                    }
                    Err(e) => Err(e),
                }
            }
            SkillAction::Patch => {
                let Some(old) = parsed.old_text else {
                    return Ok(ToolOutput {
                        content: "old_text is required for action='patch'".to_string(),
                        is_error: true,
                    });
                };
                let new_text = parsed.content.unwrap_or_default();
                match read_skill_detail(&self.layout, slug) {
                    Ok(existing) => {
                        let count = existing.content.matches(&old).count();
                        if count != 1 {
                            Err(ZhermexError::Validation(format!(
                                "expected 1 match for old_text in skill '{slug}', found {count}"
                            )))
                        } else {
                            let updated = existing.content.replacen(&old, &new_text, 1);
                            match write_skill_content(&self.layout, slug, &updated) {
                                Ok(d) => {
                                    tracing::info!(
                                        event = "skill.updated",
                                        request_id = %req_id,
                                        run_id = %run_id,
                                        session_id = %session_id,
                                        profile = %ctx.profile_slug,
                                        user_id = %user_id,
                                        skill_slug = %d.slug,
                                        actor = "tool",
                                        "skill.updated"
                                    );
                                    Ok(format!("Patched skill '{}'.", d.slug))
                                }
                                Err(e) => Err(e),
                            }
                        }
                    }
                    Err(e) => Err(e),
                }
            }
            SkillAction::Delete => {
                // Resolve first so the event carries the full slug, not the short name.
                let full = resolve_skill_slug(&self.layout, slug)?;
                match delete_skill(&self.layout, slug) {
                    Ok(true) => {
                        let name = full.unwrap_or_else(|| slug.to_string());
                        tracing::info!(
                            event = "skill.deleted",
                            request_id = %req_id,
                            run_id = %run_id,
                            session_id = %session_id,
                            profile = %ctx.profile_slug,
                            user_id = %user_id,
                            skill_slug = %name,
                            actor = "tool",
                            "skill.deleted"
                        );
                        Ok(format!("Deleted skill '{name}'."))
                    }
                    Ok(false) => Ok(format!("Skill '{slug}' did not exist.")),
                    Err(e) => Err(e),
                }
            }
        };

        match res {
            Ok(msg) => Ok(ToolOutput {
                content: msg,
                is_error: false,
            }),
            Err(e) => Ok(ToolOutput {
                content: e.to_string(),
                is_error: true,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zhermex_core::profile::HomeLayout;

    fn setup() -> (tempfile::TempDir, ProfileLayout) {
        let dir = tempfile::tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        home.ensure_initialized().unwrap();
        let profile = home.profile("default").unwrap();
        (dir, profile)
    }

    #[test]
    fn writes_reads_and_deletes_nested_skills() {
        let (_dir, layout) = setup();

        let created = write_skill_content(
            &layout,
            "devops/dockstack-api",
            "---\nname: Dockstack API\ndescription: Docks\n---\n# Steps\n",
        )
        .unwrap();
        assert_eq!(created.slug, "devops/dockstack-api");
        assert_eq!(created.category.as_deref(), Some("devops"));

        // Short name resolves to the nested skill.
        let by_short_name = read_skill_detail(&layout, "dockstack-api").unwrap();
        assert_eq!(by_short_name.slug, "devops/dockstack-api");
        // And short-name updates hit the same directory.
        write_skill_content(&layout, "dockstack-api", "# Updated\n").unwrap();
        assert_eq!(
            read_skill_detail(&layout, "devops/dockstack-api")
                .unwrap()
                .content,
            "# Updated\n"
        );

        assert!(delete_skill(&layout, "dockstack-api").unwrap());
        assert!(!layout.skills_dir().join("devops/dockstack-api").exists());
    }

    #[test]
    fn rejects_traversal_and_ambiguous_short_names() {
        let (_dir, layout) = setup();
        write_skill_content(&layout, "a/dup", "---\n---\n# A\n").unwrap();
        write_skill_content(&layout, "b/dup", "---\n---\n# B\n").unwrap();

        assert!(matches!(
            read_skill_detail(&layout, "../escape"),
            Err(ZhermexError::Validation(_))
        ));
        assert!(matches!(
            read_skill_detail(&layout, "dup"),
            Err(ZhermexError::Validation(_))
        ));
        assert!(matches!(
            read_skill_detail(&layout, "missing"),
            Err(ZhermexError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn escapes_yaml_frontmatter_description() {
        use tokio_util::sync::CancellationToken;

        let (_dir, layout) = setup();
        let tool = SkillManageTool::new(layout.clone());
        let ctx = ToolContext {
            profile_slug: "default".to_string(),
            workspace_dir: _dir.path().to_path_buf(),
            session_id: None,
            run_id: None,
            request_id: None,
            user_id: None,
            cancel: CancellationToken::new(),
            on_output: None,
        };

        let out = tool
            .execute(
                &ctx,
                json!({
                    "action": "create",
                    "name": "devops/stacks",
                    "description": "Docker: \"stacks\"\nwith a second line",
                    "content": "# Steps\n"
                }),
            )
            .await
            .unwrap();
        assert!(!out.is_error, "{}", out.content);

        let detail = read_skill_detail(&layout, "devops/stacks").unwrap();
        assert_eq!(detail.name, "stacks");
        assert!(detail.description.contains("Docker: \"stacks\""));
    }
}
