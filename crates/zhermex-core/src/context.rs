use std::path::Path;

use serde::Deserialize;

use crate::config::{ProfileConfig, SecretsProviderKind};
use crate::error::Result;
use crate::profile::ProfileLayout;
use crate::traits::{ChatMessage, ContentPart, MessageRole};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillSummary {
    pub name: String,
    pub description: String,
    pub slug: String,
    pub category: Option<String>,
}

/// A skill explicitly invoked for a run whose full `SKILL.md` is injected into
/// the mutable system context block (`<preloaded_skills>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreloadedSkill {
    pub slug: String,
    pub content: String,
    pub files: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct SkillFrontmatter {
    name: Option<String>,
    description: Option<String>,
}

/// Recursively scans `skills/**/SKILL.md` for frontmatter metadata (progressive disclosure).
/// Nested folders are treated as categories (`devops/dockstack-api`); hidden folders and
/// `__pycache__` are skipped, and a skill's own subfolders (`references/`, `scripts/`) are not
/// descended into.
pub fn discover_skills(skills_dir: &Path) -> Vec<SkillSummary> {
    let mut skills = Vec::new();
    collect_skills(skills_dir, skills_dir, &mut skills);
    skills.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.slug.cmp(&b.slug)));
    skills
}

fn collect_skills(root: &Path, dir: &Path, out: &mut Vec<SkillSummary>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_string();
        if dir_name.starts_with('.') || dir_name == "__pycache__" {
            continue;
        }
        let skill_file = path.join("SKILL.md");
        if !skill_file.is_file() {
            collect_skills(root, &path, out);
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&skill_file) else {
            continue;
        };
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let slug = rel.to_string_lossy().replace('\\', "/");
        let category = slug.rsplit_once('/').map(|(cat, _)| cat.to_string());
        let (name, description) = parse_skill_frontmatter(&raw, &dir_name);
        out.push(SkillSummary {
            name,
            description,
            slug,
            category,
        });
    }
}

fn parse_skill_frontmatter(raw: &str, fallback_slug: &str) -> (String, String) {
    let trimmed = raw.trim_start();
    if let Some(rest) = trimmed.strip_prefix("---")
        && let Some(end_idx) = rest.find("\n---")
    {
        let yaml_block = &rest[..end_idx];
        if let Ok(fm) = serde_yaml_ng::from_str::<SkillFrontmatter>(yaml_block) {
            let name = fm
                .name
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| fallback_slug.to_string());
            let description = fm
                .description
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            return (name, description);
        }
    }

    (fallback_slug.to_string(), String::new())
}

fn read_trimmed(path: &Path) -> String {
    let Ok(content) = std::fs::read_to_string(path) else {
        return String::new();
    };
    content.trim().to_string()
}

/// Assembles the system prompt and conversation messages for an LLM turn.
pub struct ContextBuilder<'a> {
    layout: &'a ProfileLayout,
    config: &'a ProfileConfig,
}

impl<'a> ContextBuilder<'a> {
    pub fn new(layout: &'a ProfileLayout, config: &'a ProfileConfig) -> Self {
        Self { layout, config }
    }

    /// Stable prefix: SOUL, runtime environment, media instructions and secrets
    /// guidance. Kept byte-identical across turns so prompt/KV caches hit even
    /// when memory or skills change mid-session.
    pub fn build_static_system_prompt(&self) -> String {
        let mut sections = Vec::new();

        let soul = read_trimmed(&self.layout.soul_path());
        if !soul.is_empty() {
            sections.push(soul);
        }

        sections.push(format!(
            "<runtime_environment>\nProfile: {}\nWorkspace: {}\nUTC Date: {}\n</runtime_environment>",
            self.layout.slug(),
            self.layout.workspace_dir().display(),
            // Date only: keeps the system prompt byte-identical across
            // tool-calling turns so upstream LLM KV/prompt caches hit.
            chrono::Utc::now().format("%Y-%m-%d")
        ));

        sections.push(format!(
            "<media_attachments>\nTo attach a file or image you generated or produced to a reply, emit a `MEDIA:<path>` line on its own line (outside any code block), e.g. `MEDIA:chart.png` or `MEDIA:/tmp/chart.png`.\nPaths must be inside this profile workspace ({}) or `/tmp`; files saved anywhere else are NOT attached. Always save or copy the file into the workspace (preferred) or `/tmp` before emitting the line.\nRelative paths are resolved against the workspace. Multiple `MEDIA:` lines may be emitted in one response, one per file.\nSelf-contained `.html` files attached via `MEDIA:` are rendered inline as interactive sandboxed previews under a strict offline CSP (inline CSS, JS, SVG, and Canvas work; external CDN/network requests are blocked).\nTo embed an external web page inline as an interactive iframe preview, emit `MEDIA:https://...` (or `MEDIA:http://...`) on its own line.\n</media_attachments>",
            self.layout.workspace_dir().display()
        ));

        let mut secrets_doc = String::from(
            "<secrets>\n\
Never ask the user to paste passwords, API keys, or tokens into chat. Use `request_secret` instead: it pauses the run, opens a masked secure prompt, and injects the value server-side into `terminal` and `execute_code` under the exact environment variable name you requested (e.g. `$WIFI_PASSWORD` or `$GITHUB_TOKEN`) for the current run only — never exposed to the model or stored in chat history.\n\
Secret names have no imposed prefix (`ZHERMEX_*` is reserved exclusively for Zhermex global configuration variables).",
        );
        if self.config.tools.secrets.provider != SecretsProviderKind::None {
            secrets_doc.push_str(
                "\nThis profile has a persistent secret vault configured. Use `secret_manage` (`list`, `search`, `load`, `set`, `delete`) to discover secrets by name/description, load them into the current run environment without seeing their values, or store secrets (prefer `from_run_secret` for values collected via `request_secret`, and always add a clear `description` for searchability). Stored secrets can also be referenced in `profile.yaml` (MCP servers, env, web tools) as `${SECRET:<name>}`.",
            );
        }
        secrets_doc.push_str("\n</secrets>");
        sections.push(secrets_doc);

        sections.join("\n\n")
    }

    /// Mutable context appended after the stable prefix: user context, memory,
    /// skills index, any preloaded skills for this run, and the session summary.
    /// Changes here never invalidate the cached static prefix.
    pub fn build_dynamic_system_prompt(&self, session_summary: Option<&str>) -> String {
        self.build_dynamic_system_prompt_with_skills(session_summary, &[])
    }

    pub fn build_dynamic_system_prompt_with_skills(
        &self,
        session_summary: Option<&str>,
        preloaded_skills: &[PreloadedSkill],
    ) -> String {
        let mut sections = Vec::new();

        let user_md = read_trimmed(&self.layout.user_path());
        if !user_md.is_empty() {
            sections.push(format!("<user_context>\n{user_md}\n</user_context>"));
        }

        let memory_md = read_trimmed(&self.layout.memory_path());
        if !memory_md.is_empty() {
            sections.push(format!("<memory>\n{memory_md}\n</memory>"));
        }

        let skills = discover_skills(&self.layout.skills_dir());
        if !skills.is_empty() {
            let mut list = String::from("<available_skills>\n");
            for skill in skills {
                if skill.description.is_empty() {
                    list.push_str(&format!("- `{}`\n", skill.slug));
                } else {
                    list.push_str(&format!("- `{}`: {}\n", skill.slug, skill.description));
                }
            }
            list.push_str("</available_skills>");
            sections.push(list);
        }

        if !preloaded_skills.is_empty() {
            let mut block = String::from(
                "<preloaded_skills>\nThe user explicitly invoked the following skill(s) for this run. Their full SKILL.md content is already loaded below — follow them directly without calling `skill_view` unless you need a supporting file.\n",
            );
            for skill in preloaded_skills {
                if skill.files.is_empty() {
                    block.push_str(&format!("\n<skill slug=\"{}\">\n", skill.slug));
                } else {
                    block.push_str(&format!(
                        "\n<skill slug=\"{}\" files=\"{}\">\n",
                        skill.slug,
                        skill.files.join(", ")
                    ));
                }
                block.push_str(skill.content.trim_end());
                block.push_str("\n</skill>\n");
            }
            block.push_str("</preloaded_skills>");
            sections.push(block);
        }

        if let Some(summary) = session_summary.map(str::trim).filter(|s| !s.is_empty()) {
            sections.push(format!(
                "<conversation_summary>\nThe following is a compacted summary of earlier turns in this conversation:\n{summary}\n</conversation_summary>"
            ));
        }

        sections.join("\n\n")
    }

    pub fn build_system_prompt(&self) -> Result<String> {
        let static_prompt = self.build_static_system_prompt();
        let dynamic_prompt = self.build_dynamic_system_prompt(None);
        if dynamic_prompt.is_empty() {
            Ok(static_prompt)
        } else if static_prompt.is_empty() {
            Ok(dynamic_prompt)
        } else {
            Ok(format!("{static_prompt}\n\n{dynamic_prompt}"))
        }
    }

    pub fn build_messages(&self, history: Vec<ChatMessage>) -> Result<Vec<ChatMessage>> {
        self.build_messages_with_summary(None, history)
    }

    pub fn build_messages_with_summary(
        &self,
        session_summary: Option<&str>,
        history: Vec<ChatMessage>,
    ) -> Result<Vec<ChatMessage>> {
        self.build_messages_with_context(session_summary, &[], history)
    }

    pub fn build_messages_with_context(
        &self,
        session_summary: Option<&str>,
        preloaded_skills: &[PreloadedSkill],
        history: Vec<ChatMessage>,
    ) -> Result<Vec<ChatMessage>> {
        let static_prompt = self.build_static_system_prompt();
        let dynamic_prompt =
            self.build_dynamic_system_prompt_with_skills(session_summary, preloaded_skills);
        let mut messages = Vec::with_capacity(history.len() + 2);
        if !static_prompt.is_empty() {
            messages.push(ChatMessage {
                role: MessageRole::System,
                parts: vec![ContentPart::Text {
                    text: static_prompt,
                }],
            });
        }
        if !dynamic_prompt.is_empty() {
            messages.push(ChatMessage {
                role: MessageRole::System,
                parts: vec![ContentPart::Text {
                    text: dynamic_prompt,
                }],
            });
        }
        messages.extend(history);
        Ok(messages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::HomeLayout;
    use tempfile::tempdir;

    #[test]
    fn builds_system_prompt_with_soul_memory_user_and_skills() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        home.ensure_initialized().unwrap();
        let profile = home.profile("default").unwrap();
        let cfg = profile.ensure_initialized().unwrap();

        let skill_dir = profile.skills_dir().join("nixos-ops");
        std::fs::create_dir_all(&skill_dir).unwrap();
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: nixos-ops\ndescription: Manage NixOS flakes safely\n---\n# Steps\n...",
        )
        .unwrap();

        let builder = ContextBuilder::new(&profile, &cfg);
        let prompt = builder.build_system_prompt().unwrap();

        assert!(prompt.contains("You are Zhermex"));
        assert!(prompt.contains("<memory>"));
        assert!(prompt.contains("<user_context>"));
        assert!(prompt.contains("`nixos-ops`: Manage NixOS flakes safely"));
        assert!(prompt.contains("Profile: default"));
    }

    #[test]
    fn system_prompt_documents_media_attachments() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        home.ensure_initialized().unwrap();
        let profile = home.profile("default").unwrap();
        let cfg = profile.ensure_initialized().unwrap();

        let builder = ContextBuilder::new(&profile, &cfg);
        let prompt = builder.build_system_prompt().unwrap();

        assert!(prompt.contains("<media_attachments>"));
        assert!(prompt.contains("MEDIA:"));
        assert!(prompt.contains(&profile.workspace_dir().display().to_string()));
        assert!(prompt.contains("`/tmp`"));
        assert!(prompt.contains("<secrets>"));
        assert!(prompt.contains("request_secret"));
        assert!(!prompt.contains("secret_manage"));

        let mut cfg_with_vault = cfg;
        cfg_with_vault.tools.secrets.provider = SecretsProviderKind::Builtin;
        let prompt_with_vault = ContextBuilder::new(&profile, &cfg_with_vault)
            .build_system_prompt()
            .unwrap();
        assert!(prompt_with_vault.contains("secret_manage"));
        assert!(prompt_with_vault.contains("${SECRET:<name>}"));
    }

    #[test]
    fn system_prompt_is_deterministic_per_profile() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        home.ensure_initialized().unwrap();
        let profile = home.profile("default").unwrap();
        let cfg = profile.ensure_initialized().unwrap();

        let builder = ContextBuilder::new(&profile, &cfg);
        let first = builder.build_system_prompt().unwrap();
        let second = builder.build_system_prompt().unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn static_system_prefix_is_stable_when_memory_and_skills_change() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        home.ensure_initialized().unwrap();
        let profile = home.profile("default").unwrap();
        let cfg = profile.ensure_initialized().unwrap();
        let builder = ContextBuilder::new(&profile, &cfg);

        let before = builder.build_messages(Vec::new()).unwrap();
        assert_eq!(before.len(), 2);
        assert_eq!(before[0].role, MessageRole::System);
        assert_eq!(before[1].role, MessageRole::System);
        let static_prefix_before = match &before[0].parts[0] {
            ContentPart::Text { text } => text.clone(),
            other => panic!("unexpected part: {other:?}"),
        };

        std::fs::write(
            profile.memory_path(),
            "# Memory\n\nRemember the new project codename.",
        )
        .unwrap();
        let skill_dir = profile.skills_dir().join("new-skill");
        std::fs::create_dir_all(&skill_dir).unwrap();
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: new-skill\ndescription: Added mid-session\n---\n# Steps",
        )
        .unwrap();

        let after = builder
            .build_messages_with_summary(Some("earlier summary"), Vec::new())
            .unwrap();
        let static_prefix_after = match &after[0].parts[0] {
            ContentPart::Text { text } => text.clone(),
            other => panic!("unexpected part: {other:?}"),
        };
        assert_eq!(static_prefix_before, static_prefix_after);
        // Memory, skills and summary live in the trailing mutable block only.
        let dynamic_after = match &after[1].parts[0] {
            ContentPart::Text { text } => text.clone(),
            other => panic!("unexpected part: {other:?}"),
        };
        assert!(dynamic_after.contains("Remember the new project codename."));
        assert!(dynamic_after.contains("new-skill"));
        assert!(dynamic_after.contains("<conversation_summary>"));
        assert!(!static_prefix_after.contains("Remember the new project codename."));
    }

    #[test]
    fn static_system_prefix_is_stable_when_skills_are_preloaded() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        home.ensure_initialized().unwrap();
        let profile = home.profile("default").unwrap();
        let cfg = profile.ensure_initialized().unwrap();
        let builder = ContextBuilder::new(&profile, &cfg);

        let before = builder.build_messages(Vec::new()).unwrap();
        let static_before = match &before[0].parts[0] {
            ContentPart::Text { text } => text.clone(),
            other => panic!("unexpected part: {other:?}"),
        };

        let preloaded = vec![PreloadedSkill {
            slug: "devops/dockstack-api".to_string(),
            content: "---\nname: dockstack-api\ndescription: Manage stacks\n---\n# Steps\n1. Check"
                .to_string(),
            files: vec!["SKILL.md".to_string(), "references/api.md".to_string()],
        }];
        let after = builder
            .build_messages_with_context(None, &preloaded, Vec::new())
            .unwrap();
        let static_after = match &after[0].parts[0] {
            ContentPart::Text { text } => text.clone(),
            other => panic!("unexpected part: {other:?}"),
        };
        let dynamic_after = match &after[1].parts[0] {
            ContentPart::Text { text } => text.clone(),
            other => panic!("unexpected part: {other:?}"),
        };

        assert_eq!(static_before, static_after);
        assert!(!static_after.contains("<preloaded_skills>"));
        assert!(dynamic_after.contains("<preloaded_skills>"));
        assert!(dynamic_after.contains(
            "<skill slug=\"devops/dockstack-api\" files=\"SKILL.md, references/api.md\">"
        ));
        assert!(dynamic_after.contains("# Steps\n1. Check"));
    }

    #[test]
    fn discovers_nested_skills_and_reports_category() {
        let dir = tempdir().unwrap();
        let home = HomeLayout::from_root(dir.path());
        home.ensure_initialized().unwrap();
        let profile = home.profile("default").unwrap();

        let write = |rel: &str, body: &str| {
            let path = profile.skills_dir().join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        };
        write(
            "devops/homelab-docker-stacks/SKILL.md",
            "---\ndescription: Docker stacks\n---\n# Steps",
        );
        write(
            "productivity/our-home/SKILL.md",
            "---\nname: Our Home\ndescription: Household ops\n---\n# Steps",
        );
        // A skill's own annex folders must not be scanned as skills.
        write(
            "devops/homelab-docker-stacks/references/nested/SKILL.md",
            "---\ndescription: Not a skill\n---\n",
        );
        write(".hidden/secret/SKILL.md", "---\ndescription: Hidden\n---\n");

        let skills = discover_skills(&profile.skills_dir());
        let slugs: Vec<_> = skills.iter().map(|s| s.slug.as_str()).collect();
        assert_eq!(
            slugs,
            vec!["productivity/our-home", "devops/homelab-docker-stacks"]
        );
        assert_eq!(
            skills[1].category.as_deref(),
            Some("devops"),
            "nested skill keeps its category"
        );
        assert_eq!(skills[1].name, "homelab-docker-stacks");
        assert_eq!(skills[0].name, "Our Home");
    }
}
