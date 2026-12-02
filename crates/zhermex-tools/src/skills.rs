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
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SkillDetail {
    pub slug: String,
    pub name: String,
    pub description: String,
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
        })
        .collect()
}

pub fn read_skill_detail(layout: &ProfileLayout, slug: &str) -> Result<SkillDetail> {
    validate_slug(slug)?;
    let dir = layout.skills_dir().join(slug);
    let skill_md = dir.join("SKILL.md");
    if !skill_md.is_file() {
        return Err(ZhermexError::NotFound(format!("skill '{slug}' not found")));
    }

    let content = std::fs::read_to_string(&skill_md)?;
    let summary = discover_skills(&layout.skills_dir())
        .into_iter()
        .find(|s| s.slug == slug);
    let (name, description) = match summary {
        Some(s) => (s.name, s.description),
        None => (slug.to_string(), String::new()),
    };

    let mut files = Vec::new();
    collect_relative_files(&dir, &dir, &mut files);
    files.sort();

    Ok(SkillDetail {
        slug: slug.to_string(),
        name,
        description,
        content,
        files,
    })
}

pub fn write_skill_content(
    layout: &ProfileLayout,
    slug: &str,
    content: &str,
) -> Result<SkillDetail> {
    validate_slug(slug)?;
    let dir = layout.skills_dir().join(slug);
    std::fs::create_dir_all(&dir)?;
    let skill_md = dir.join("SKILL.md");
    let tmp = dir.join("SKILL.md.tmp");
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, &skill_md)?;
    read_skill_detail(layout, slug)
}

pub fn delete_skill(layout: &ProfileLayout, slug: &str) -> Result<bool> {
    validate_slug(slug)?;
    let dir = layout.skills_dir().join(slug);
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
                    "name": { "type": "string", "description": "Skill slug to view; omit to list all skills" },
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
            validate_slug(slug)?;
            let full = self.layout.skills_dir().join(slug).join(rel);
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
                    "name": { "type": "string", "description": "Skill slug (lowercase letters, digits, '-' and '_')" },
                    "description": { "type": "string", "description": "Short description for YAML frontmatter (used on create if content lacks frontmatter)" },
                    "content": { "type": "string", "description": "Full SKILL.md content (or replacement text for patch)" },
                    "old_text": { "type": "string", "description": "Exact existing text when action='patch'" }
                },
                "required": ["action", "name"]
            }),
        }
    }

    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<ToolOutput> {
        let parsed: SkillManageArgs = serde_json::from_value(args)
            .map_err(|e| ZhermexError::Validation(format!("invalid skill_manage args: {e}")))?;
        let slug = parsed.name.trim();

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
                    format!("---\nname: {slug}\ndescription: {desc}\n---\n\n{body}")
                };
                write_skill_content(&self.layout, slug, &final_md)
                    .map(|d| format!("Saved skill '{}' ({} bytes).", d.slug, d.content.len()))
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
                            write_skill_content(&self.layout, slug, &updated)
                                .map(|d| format!("Patched skill '{}'.", d.slug))
                        }
                    }
                    Err(e) => Err(e),
                }
            }
            SkillAction::Delete => delete_skill(&self.layout, slug).map(|deleted| {
                if deleted {
                    format!("Deleted skill '{slug}'.")
                } else {
                    format!("Skill '{slug}' did not exist.")
                }
            }),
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
