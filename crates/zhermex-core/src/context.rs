use std::path::Path;

use serde::Deserialize;

use crate::config::ProfileConfig;
use crate::error::Result;
use crate::profile::ProfileLayout;
use crate::traits::{ChatMessage, ContentPart, MessageRole};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillSummary {
    pub name: String,
    pub description: String,
    pub slug: String,
}

#[derive(Debug, Deserialize)]
struct SkillFrontmatter {
    name: Option<String>,
    description: Option<String>,
}

/// Scans `skills/*/SKILL.md` for frontmatter metadata (progressive disclosure).
pub fn discover_skills(skills_dir: &Path) -> Vec<SkillSummary> {
    let Ok(entries) = std::fs::read_dir(skills_dir) else {
        return Vec::new();
    };

    let mut skills = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let skill_file = path.join("SKILL.md");
        if !skill_file.is_file() {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&skill_file) else {
            continue;
        };
        let slug = entry.file_name().to_string_lossy().to_string();
        let (name, description) = parse_skill_frontmatter(&raw, &slug);
        skills.push(SkillSummary {
            name,
            description,
            slug,
        });
    }

    skills.sort_by(|a, b| a.name.cmp(&b.name));
    skills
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
    _config: &'a ProfileConfig,
}

impl<'a> ContextBuilder<'a> {
    pub fn new(layout: &'a ProfileLayout, config: &'a ProfileConfig) -> Self {
        Self {
            layout,
            _config: config,
        }
    }

    pub fn build_system_prompt(&self) -> Result<String> {
        let mut sections = Vec::new();

        let soul = read_trimmed(&self.layout.soul_path());
        if !soul.is_empty() {
            sections.push(soul);
        }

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
                    list.push_str(&format!("- `{}`\n", skill.name));
                } else {
                    list.push_str(&format!("- `{}`: {}\n", skill.name, skill.description));
                }
            }
            list.push_str("</available_skills>");
            sections.push(list);
        }

        sections.push(format!(
            "<runtime_environment>\nProfile: {}\nWorkspace: {}\nUTC Time: {}\n</runtime_environment>",
            self.layout.slug(),
            self.layout.workspace_dir().display(),
            chrono::Utc::now().to_rfc3339()
        ));

        Ok(sections.join("\n\n"))
    }

    pub fn build_messages(&self, history: Vec<ChatMessage>) -> Result<Vec<ChatMessage>> {
        self.build_messages_with_summary(None, history)
    }

    pub fn build_messages_with_summary(
        &self,
        session_summary: Option<&str>,
        history: Vec<ChatMessage>,
    ) -> Result<Vec<ChatMessage>> {
        let mut system_prompt = self.build_system_prompt()?;
        if let Some(summary) = session_summary.map(str::trim).filter(|s| !s.is_empty()) {
            system_prompt.push_str(&format!(
                "\n\n<conversation_summary>\nThe following is a compacted summary of earlier turns in this conversation:\n{summary}\n</conversation_summary>"
            ));
        }
        let mut messages = Vec::with_capacity(history.len() + 1);
        messages.push(ChatMessage {
            role: MessageRole::System,
            parts: vec![ContentPart::Text {
                text: system_prompt,
            }],
        });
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
}
