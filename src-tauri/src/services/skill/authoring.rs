//! Skill editor and project-scoped skills (EX-09).
//!
//! * Create / edit a skill's `SKILL.md` in the app. The front matter is
//!   validated with the Agent Skills rules (`name`: lowercase letters, digits
//!   and hyphens, at most 64 characters, no reserved words; `description`:
//!   1–1024 characters; no XML tags). A new skill lives in the SSOT folder like
//!   any other (`local:<name>`) and is synced to the apps it is enabled for.
//! * Export a skill as a zip (`<name>/SKILL.md`, ...) that
//!   `install_skills_from_zip` accepts.
//! * Install a skill into a project: a real copy (projects are usually
//!   committed) under the app's project skills folder, e.g.
//!   `<project>/.claude/skills/<name>`.

use std::io::Write as _;

use serde::Serialize;

use super::*;
use crate::error::AppError;

/// Result of checking a `SKILL.md`.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillMdCheck {
    pub name: Option<String>,
    pub description: Option<String>,
    /// Problems, as i18n keys under `skills.editor.errors` (empty = valid).
    pub errors: Vec<String>,
}

impl SkillMdCheck {
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }
}

const RESERVED: [&str; 2] = ["anthropic", "claude"];

fn has_xml_tag(s: &str) -> bool {
    static TAG: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    TAG.get_or_init(|| regex::Regex::new(r"</?[A-Za-z][^<>]*>").expect("valid regex"))
        .is_match(s)
}

/// Validate the front matter of a `SKILL.md`.
pub fn check_skill_md(content: &str) -> SkillMdCheck {
    let mut out = SkillMdCheck {
        name: None,
        description: None,
        errors: Vec::new(),
    };
    let text = content.trim_start_matches('\u{feff}');
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        out.errors.push("frontMatterMissing".into());
        return out;
    };
    let end = rest.find("\n---").filter(|&i| {
        let after = &rest[i + 4..];
        after.is_empty() || after.starts_with('\n') || after.starts_with("\r\n")
    });
    let Some(end) = end else {
        out.errors.push("frontMatterMissing".into());
        return out;
    };
    let yaml: serde_yaml::Value = match serde_yaml::from_str(&rest[..end]) {
        Ok(v @ serde_yaml::Value::Mapping(_)) => v,
        _ => {
            out.errors.push("frontMatterInvalid".into());
            return out;
        }
    };
    let field = |k: &str| {
        yaml.get(k)
            .and_then(serde_yaml::Value::as_str)
            .map(str::trim)
    };
    match field("name") {
        None | Some("") => out.errors.push("nameMissing".into()),
        Some(name) => {
            let ok_chars = name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
            if !ok_chars || name.len() > 64 || name.starts_with('-') || name.ends_with('-') {
                out.errors.push("nameInvalid".into());
            } else if RESERVED.iter().any(|r| name.contains(r)) {
                out.errors.push("nameReserved".into());
            }
            out.name = Some(name.to_string());
        }
    }
    match field("description") {
        None | Some("") => out.errors.push("descriptionMissing".into()),
        Some(d) => {
            if d.chars().count() > 1024 {
                out.errors.push("descriptionTooLong".into());
            }
            if has_xml_tag(d) {
                out.errors.push("descriptionXml".into());
            }
            out.description = Some(d.to_string());
        }
    }
    out
}

fn invalid(check: &SkillMdCheck) -> AppError {
    AppError::localized(
        "skill.invalid_skill_md",
        format!("SKILL.md 无效：{}", check.errors.join(", ")),
        format!("SKILL.md is not valid: {}", check.errors.join(", ")),
    )
}

fn any_err(e: impl std::fmt::Display) -> AppError {
    AppError::Message(e.to_string())
}

fn write_skill_md(dir: &Path, content: &str) -> Result<(), AppError> {
    fs::create_dir_all(dir).map_err(|e| AppError::io(dir, e))?;
    crate::config::atomic_write(&dir.join("SKILL.md"), content.as_bytes())
}

/// Project skills folder of `app`, relative to the project root.
pub fn project_skills_rel(app: &AppType) -> Option<&'static str> {
    match app {
        AppType::Claude => Some(".claude/skills"),
        AppType::Codex => Some(".codex/skills"),
        AppType::Gemini => Some(".gemini/skills"),
        AppType::GrokBuild => Some(".grok/skills"),
        AppType::OpenCode => Some(".opencode/skills"),
        AppType::ClaudeDesktop | AppType::OpenClaw | AppType::Hermes => None,
    }
}

impl SkillService {
    /// Create a skill from `SKILL.md` text and enable it for `apps`.
    pub fn create_skill(
        db: &Arc<Database>,
        content: &str,
        apps: &[AppType],
    ) -> Result<InstalledSkill, AppError> {
        let check = check_skill_md(content);
        if !check.is_valid() {
            return Err(invalid(&check));
        }
        let name = check.name.clone().unwrap_or_default();
        let ssot = Self::get_ssot_dir().map_err(any_err)?;
        let dir = ssot.join(&name);
        let taken = db
            .get_all_installed_skills()?
            .values()
            .any(|s| s.directory.eq_ignore_ascii_case(&name));
        if taken || dir.exists() {
            return Err(AppError::localized(
                "skill.already_exists",
                format!("已存在名为 '{name}' 的 Skill"),
                format!("A skill named '{name}' already exists"),
            ));
        }
        write_skill_md(&dir, content)?;
        let mut skill_apps = SkillApps::default();
        for app in apps {
            skill_apps.set_enabled_for(app, true);
        }
        let skill = InstalledSkill {
            id: format!("local:{name}"),
            name: name.clone(),
            description: check.description,
            directory: name.clone(),
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps: skill_apps,
            installed_at: chrono::Utc::now().timestamp(),
            content_hash: Self::compute_dir_hash(&dir).ok(),
            updated_at: 0,
        };
        db.save_skill(&skill)?;
        for app in apps {
            Self::sync_to_app_dir(&name, app).map_err(any_err)?;
        }
        Ok(skill)
    }

    fn installed(db: &Arc<Database>, id: &str) -> Result<InstalledSkill, AppError> {
        db.get_all_installed_skills()?
            .shift_remove(id)
            .ok_or_else(|| AppError::InvalidInput(format!("skill '{id}' not found")))
    }

    /// The skill's `SKILL.md` text.
    pub fn read_skill_md(db: &Arc<Database>, id: &str) -> Result<String, AppError> {
        let skill = Self::installed(db, id)?;
        let path = Self::get_ssot_dir()
            .map_err(any_err)?
            .join(&skill.directory)
            .join("SKILL.md");
        fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))
    }

    /// Replace the skill's `SKILL.md` (the name must stay the same: it is
    /// the folder name every app sees) and re-sync the enabled apps.
    pub fn update_skill_md(
        db: &Arc<Database>,
        id: &str,
        content: &str,
    ) -> Result<InstalledSkill, AppError> {
        let mut skill = Self::installed(db, id)?;
        let check = check_skill_md(content);
        if !check.is_valid() {
            return Err(invalid(&check));
        }
        if check.name.as_deref() != Some(skill.directory.as_str()) {
            return Err(AppError::localized(
                "skill.rename_not_supported",
                "不能修改 Skill 的 name（它是各应用看到的文件夹名）；请新建一个 Skill。",
                "The skill's name cannot change (it is the folder name the apps see); create a new skill instead.",
            ));
        }
        let dir = Self::get_ssot_dir()
            .map_err(any_err)?
            .join(&skill.directory);
        write_skill_md(&dir, content)?;
        skill.description = check.description;
        skill.content_hash = Self::compute_dir_hash(&dir).ok();
        skill.updated_at = chrono::Utc::now().timestamp();
        db.save_skill(&skill)?;
        for app in AppType::all().filter(|a| skill.apps.is_enabled_for(a)) {
            Self::sync_to_app_dir(&skill.directory, &app).map_err(any_err)?;
        }
        Ok(skill)
    }

    /// Write the skill folder as a zip (`<name>/...`) to `dest`.
    pub fn export_skill_zip(db: &Arc<Database>, id: &str, dest: &Path) -> Result<(), AppError> {
        let skill = Self::installed(db, id)?;
        let src = Self::get_ssot_dir()
            .map_err(any_err)?
            .join(&skill.directory);
        let mut files = Vec::new();
        Self::collect_files_for_hash(&src, &src, &mut files).map_err(any_err)?;
        files.sort();
        let tmp = dest.with_extension("zip.tmp");
        let file = fs::File::create(&tmp).map_err(|e| AppError::io(&tmp, e))?;
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let result = (|| -> Result<(), AppError> {
            for path in &files {
                let rel = path.strip_prefix(&src).map_err(any_err)?;
                let name = std::iter::once(skill.directory.clone())
                    .chain(
                        rel.components()
                            .map(|c| c.as_os_str().to_string_lossy().to_string()),
                    )
                    .collect::<Vec<_>>()
                    .join("/");
                zip.start_file(name, opts).map_err(any_err)?;
                let bytes = fs::read(path).map_err(|e| AppError::io(path, e))?;
                zip.write_all(&bytes).map_err(any_err)?;
            }
            zip.finish().map_err(any_err)?;
            Ok(())
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        fs::rename(&tmp, dest).map_err(|e| AppError::io(dest, e))
    }

    /// Copy a skill into `<project>/<app's project skills folder>/<name>`.
    pub fn install_skill_to_project(
        db: &Arc<Database>,
        id: &str,
        project_dir: &str,
        app: &AppType,
        overwrite: bool,
    ) -> Result<String, AppError> {
        let skill = Self::installed(db, id)?;
        let root = PathBuf::from(project_dir.trim());
        if !root.is_absolute() || !root.is_dir() {
            return Err(AppError::InvalidInput(format!(
                "'{project_dir}' is not an existing project folder"
            )));
        }
        let rel = project_skills_rel(app).ok_or_else(|| {
            AppError::InvalidInput(format!("{} has no project skills folder", app.as_str()))
        })?;
        let src = Self::get_ssot_dir()
            .map_err(any_err)?
            .join(&skill.directory);
        let dest = root.join(rel).join(&skill.directory);
        if dest.exists() || Self::is_symlink(&dest) {
            if !overwrite {
                return Err(AppError::localized(
                    "skill.project_exists",
                    format!("项目中已存在 {}", dest.display()),
                    format!("{} already exists in the project", dest.display()),
                ));
            }
            if Self::is_symlink(&dest) {
                fs::remove_file(&dest).map_err(|e| AppError::io(&dest, e))?;
            } else {
                fs::remove_dir_all(&dest).map_err(|e| AppError::io(&dest, e))?;
            }
        }
        Self::copy_dir_recursive(&src, &dest).map_err(any_err)?;
        Ok(dest.to_string_lossy().to_string())
    }
}

#[cfg(test)]
#[path = "authoring_tests.rs"]
mod tests;
