//! ZIP installation and hardened archive extraction.

use super::*;

/// ZIP 解压限制，防御 zip bomb 与超大归档
pub(crate) struct ZipLimits {
    pub max_download_bytes: u64,
    pub max_entries: usize,
    pub max_total_uncompressed: u64,
    pub max_entry_uncompressed: u64,
    pub max_compression_ratio: u64,
}

impl ZipLimits {
    pub(crate) const DEFAULT: ZipLimits = ZipLimits {
        max_download_bytes: 100 * 1024 * 1024,
        max_entries: 5_000,
        max_total_uncompressed: 200 * 1024 * 1024,
        max_entry_uncompressed: 50 * 1024 * 1024,
        max_compression_ratio: 200,
    };
}

/// 安全解压 ZIP 到 `dest`：
/// - 使用 `enclosed_name()` 拒绝绝对路径和 `..` 穿越（zip-slip）
/// - 限制条目数、单文件/总解压体积与压缩比（zip bomb）
/// - 符号链接条目不会创建为真实 symlink，只在归档内解析并复制目标内容
/// - `strip_root` 为 true 时剥离统一的顶层目录（GitHub 归档格式）
pub(crate) fn safe_extract_zip<R: std::io::Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    dest: &Path,
    strip_root: bool,
    limits: &ZipLimits,
) -> Result<()> {
    use std::io::Read;

    if archive.len() > limits.max_entries {
        return Err(anyhow!(
            "ZIP archive has too many entries ({} > {})",
            archive.len(),
            limits.max_entries
        ));
    }

    let root: Option<PathBuf> = if strip_root {
        let first = archive.by_index(0)?;
        first
            .enclosed_name()
            .and_then(|p| p.components().next().map(|c| PathBuf::from(c.as_os_str())))
    } else {
        None
    };

    let mut total: u64 = 0;
    let mut symlinks: Vec<(PathBuf, String)> = Vec::new();

    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let Some(enclosed) = file.enclosed_name() else {
            log::warn!(
                "跳过不安全的 ZIP 条目: {}",
                file.name().map(|n| n.into_owned()).unwrap_or_default()
            );
            continue;
        };
        let relative: PathBuf = match &root {
            Some(root) => match enclosed.strip_prefix(root) {
                Ok(rel) => rel.to_path_buf(),
                Err(_) => continue,
            },
            None => enclosed.to_path_buf(),
        };
        if relative.as_os_str().is_empty() {
            continue;
        }
        let outpath = dest.join(&relative);

        if file.is_symlink() {
            let mut target = String::new();
            file.by_ref().take(4096).read_to_string(&mut target)?;
            symlinks.push((outpath, target.trim().to_string()));
            continue;
        }
        if file.is_dir() {
            fs::create_dir_all(&outpath)?;
            continue;
        }

        let declared = file.size();
        let compressed = file.compressed_size().max(1);
        if declared > limits.max_entry_uncompressed
            || declared / compressed > limits.max_compression_ratio
        {
            return Err(anyhow!(
                "ZIP entry {} exceeds extraction limits",
                relative.display()
            ));
        }
        if let Some(parent) = outpath.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut outfile = fs::File::create(&outpath)?;
        // 不信任头部声明的大小：实际读取时同样限流
        let remaining = limits
            .max_total_uncompressed
            .saturating_sub(total)
            .min(limits.max_entry_uncompressed);
        let written = std::io::copy(&mut file.by_ref().take(remaining + 1), &mut outfile)?;
        if written > remaining {
            return Err(anyhow!("ZIP archive exceeds extraction size limit"));
        }
        total += written;
    }

    SkillService::resolve_symlinks_in_dir(dest, &symlinks)?;
    Ok(())
}

impl SkillService {
    // ========== 从 ZIP 文件安装 ==========

    /// 从本地 ZIP 文件安装 Skills
    ///
    /// 流程：
    /// 1. 解压 ZIP 到临时目录
    /// 2. 扫描目录查找包含 SKILL.md 的技能
    /// 3. 复制到 SSOT 并保存到数据库
    /// 4. 同步到当前应用目录
    pub fn install_from_zip(
        db: &Arc<Database>,
        zip_path: &Path,
        current_app: &AppType,
    ) -> Result<Vec<InstalledSkill>> {
        Self::install_from_zip_in(db, zip_path, current_app, &std::env::temp_dir())
    }

    pub(crate) fn install_from_zip_in(
        db: &Arc<Database>,
        zip_path: &Path,
        current_app: &AppType,
        temp_root: &Path,
    ) -> Result<Vec<InstalledSkill>> {
        // 解压到临时目录；守卫离开作用域（含任何错误返回）时自动删除
        let temp_guard = Self::extract_local_zip_in(zip_path, temp_root)?;
        let temp_dir = temp_guard.path().to_path_buf();

        // 扫描所有包含 SKILL.md 的目录
        let skill_dirs = Self::scan_skills_in_dir(&temp_dir)?;

        if skill_dirs.is_empty() {
            return Err(anyhow!(format_skill_error(
                "NO_SKILLS_IN_ZIP",
                &[],
                Some("checkZipContent"),
            )));
        }

        let ssot_dir = Self::get_ssot_dir()?;
        let mut installed = Vec::new();
        let existing_skills = db.get_all_installed_skills()?;
        let zip_stem = zip_path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string());

        for skill_dir in skill_dirs {
            // 解析元数据（提前解析，用于确定安装名）
            let skill_md = skill_dir.join("SKILL.md");
            let meta = if skill_md.exists() {
                Self::parse_skill_metadata_static(&skill_md).ok()
            } else {
                None
            };

            // 获取目录名称作为安装名
            // 当 SKILL.md 在 ZIP 根目录时，skill_dir == temp_dir，
            // file_name() 会返回临时目录名（如 .tmpDZKGpF），需要回退到其他来源
            let install_name = {
                let dir_name = skill_dir
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();

                if skill_dir == temp_dir || dir_name.is_empty() || dir_name.starts_with('.') {
                    // SKILL.md 在根目录：优先用元数据 name，否则用 ZIP 文件名
                    meta.as_ref()
                        .and_then(|m| m.name.as_deref())
                        .and_then(Self::sanitize_install_name)
                        .or_else(|| zip_stem.as_deref().and_then(Self::sanitize_install_name))
                } else {
                    Self::sanitize_install_name(&dir_name)
                        .or_else(|| {
                            meta.as_ref()
                                .and_then(|m| m.name.as_deref())
                                .and_then(Self::sanitize_install_name)
                        })
                        .or_else(|| zip_stem.as_deref().and_then(Self::sanitize_install_name))
                }
            };
            let install_name = match install_name {
                Some(name) => name,
                None => {
                    return Err(anyhow!(format_skill_error(
                        "INVALID_SKILL_DIRECTORY",
                        &[("zip", &zip_path.display().to_string())],
                        Some("checkZipContent"),
                    )));
                }
            };

            // 检查是否已有同名 directory 的 skill
            let conflict = existing_skills
                .values()
                .find(|s| s.directory.eq_ignore_ascii_case(&install_name));

            if let Some(existing) = conflict {
                log::warn!(
                    "Skill directory '{}' already exists (from {}), skipping",
                    install_name,
                    existing.id
                );
                continue;
            }

            let (name, description) = match meta {
                Some(m) => (
                    m.name.unwrap_or_else(|| install_name.clone()),
                    m.description,
                ),
                None => (install_name.clone(), None),
            };

            // 复制到 SSOT
            let dest = ssot_dir.join(&install_name);
            if dest.exists() {
                let _ = fs::remove_dir_all(&dest);
            }
            Self::copy_dir_recursive(&skill_dir, &dest)?;

            // 计算内容哈希
            let content_hash = Self::compute_dir_hash(&dest).ok();

            // 创建 InstalledSkill 记录
            let skill = InstalledSkill {
                id: format!("local:{install_name}"),
                name,
                description,
                directory: install_name.clone(),
                repo_owner: None,
                repo_name: None,
                repo_branch: None,
                readme_url: None,
                apps: SkillApps::only(current_app),
                installed_at: chrono::Utc::now().timestamp(),
                content_hash,
                updated_at: 0,
            };

            // 保存到数据库
            db.save_skill(&skill)?;

            // 同步到当前应用目录
            Self::sync_to_app_dir(&install_name, current_app)?;

            log::info!(
                "Skill {} installed from ZIP, enabled for {:?}",
                skill.name,
                current_app
            );
            installed.push(skill);
        }

        Ok(installed)
    }

    /// 解压本地 ZIP 文件到临时目录
    /// Extract into a fresh temp dir under `temp_root`. The returned guard
    /// deletes the directory when dropped (on every success and error path).
    pub(crate) fn extract_local_zip_in(
        zip_path: &Path,
        temp_root: &Path,
    ) -> Result<tempfile::TempDir> {
        let file = fs::File::open(zip_path)
            .with_context(|| format!("Failed to open ZIP file: {}", zip_path.display()))?;

        let mut archive = zip::ZipArchive::new(file)
            .with_context(|| format!("Failed to read ZIP file: {}", zip_path.display()))?;

        if archive.is_empty() {
            return Err(anyhow!(format_skill_error(
                "EMPTY_ARCHIVE",
                &[],
                Some("checkZipContent"),
            )));
        }

        let temp_dir = tempfile::tempdir_in(temp_root)?;
        safe_extract_zip(&mut archive, temp_dir.path(), false, &ZipLimits::DEFAULT)?;
        Ok(temp_dir)
    }
}

#[cfg(test)]
mod safe_zip_tests {
    use super::*;
    use std::io::Write;

    fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            for (name, data) in entries {
                zip.start_file(*name, opts).unwrap();
                zip.write_all(data).unwrap();
            }
            zip.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn zip_slip_entries_are_skipped() {
        let data = build_zip(&[
            ("ok/SKILL.md", b"hi"),
            ("../evil.txt", b"x"),
            ("/abs.txt", b"x"),
        ]);
        let parent = tempfile::tempdir().unwrap();
        let dest = parent.path().join("out");
        fs::create_dir_all(&dest).unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
        safe_extract_zip(&mut archive, &dest, false, &ZipLimits::DEFAULT).unwrap();
        assert!(dest.join("ok/SKILL.md").exists());
        assert!(!parent.path().join("evil.txt").exists());
    }

    #[test]
    fn strips_github_root_directory() {
        let data = build_zip(&[("repo-main/a/SKILL.md", b"hi")]);
        let dest = tempfile::tempdir().unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
        safe_extract_zip(&mut archive, dest.path(), true, &ZipLimits::DEFAULT).unwrap();
        assert!(dest.path().join("a/SKILL.md").exists());
    }

    #[test]
    fn zip_bomb_is_rejected() {
        let big = vec![0u8; 4 * 1024 * 1024];
        let data = build_zip(&[("bomb.bin", &big)]);
        let dest = tempfile::tempdir().unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
        let limits = ZipLimits {
            max_download_bytes: u64::MAX,
            max_entries: 10,
            max_total_uncompressed: 1024 * 1024,
            max_entry_uncompressed: 1024 * 1024,
            max_compression_ratio: 1_000_000,
        };
        assert!(safe_extract_zip(&mut archive, dest.path(), false, &limits).is_err());
        // compression ratio limit also catches it with defaults
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(build_zip(&[("bomb.bin", &big)]))).unwrap();
        assert!(safe_extract_zip(&mut archive, dest.path(), false, &ZipLimits::DEFAULT).is_err());
    }

    #[test]
    fn too_many_entries_rejected() {
        let names: Vec<String> = (0..20).map(|i| format!("f{i}")).collect();
        let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        let data = build_zip(&entries);
        let dest = tempfile::tempdir().unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
        let limits = ZipLimits {
            max_entries: 5,
            ..ZipLimits::DEFAULT
        };
        assert!(safe_extract_zip(&mut archive, dest.path(), false, &limits).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn copy_dir_recursive_skips_symlinks() {
        let src = tempfile::tempdir().unwrap();
        fs::write(src.path().join("a.txt"), b"a").unwrap();
        std::os::unix::fs::symlink("/etc/hostname", src.path().join("link")).unwrap();
        std::os::unix::fs::symlink(src.path(), src.path().join("loop")).unwrap();
        let dest = tempfile::tempdir().unwrap();
        SkillService::copy_dir_recursive(src.path(), &dest.path().join("out")).unwrap();
        assert!(dest.path().join("out/a.txt").exists());
        assert!(!dest.path().join("out/link").exists());
        assert!(!dest.path().join("out/loop").exists());
    }

    fn entries(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn temp_dirs_are_removed_on_every_install_error_path() {
        let temp_root = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::memory().unwrap());

        // 1. archive without any SKILL.md -> NO_SKILLS_IN_ZIP after extraction
        let no_skills = work.path().join("no-skills.zip");
        fs::write(&no_skills, build_zip(&[("readme.txt", b"hi")])).unwrap();
        let err =
            SkillService::install_from_zip_in(&db, &no_skills, &AppType::Claude, temp_root.path())
                .unwrap_err();
        assert!(err.to_string().contains("NO_SKILLS_IN_ZIP"), "{err}");
        assert!(entries(temp_root.path()).is_empty(), "temp dir leaked");

        // 2. SKILL.md at the archive root with no usable install name
        let root_skill = work.path().join(".zip");
        fs::write(&root_skill, build_zip(&[("SKILL.md", b"no front matter")])).unwrap();
        let _ =
            SkillService::install_from_zip_in(&db, &root_skill, &AppType::Claude, temp_root.path());
        assert!(entries(temp_root.path()).is_empty(), "temp dir leaked");

        // 3. corrupt archive -> fails before extraction, nothing created
        let corrupt = work.path().join("corrupt.zip");
        fs::write(&corrupt, b"not a zip").unwrap();
        assert!(SkillService::install_from_zip_in(
            &db,
            &corrupt,
            &AppType::Claude,
            temp_root.path()
        )
        .is_err());
        assert!(entries(temp_root.path()).is_empty());

        // 4. successful extraction keeps the dir only while the guard lives
        let ok = work.path().join("ok.zip");
        fs::write(
            &ok,
            build_zip(&[("demo/SKILL.md", b"---\nname: demo\n---\n")]),
        )
        .unwrap();
        let guard = SkillService::extract_local_zip_in(&ok, temp_root.path()).unwrap();
        assert_eq!(entries(temp_root.path()).len(), 1);
        drop(guard);
        assert!(entries(temp_root.path()).is_empty());
    }

    #[test]
    fn staged_copy_is_cleaned_up_when_the_copy_fails() {
        let root = tempfile::tempdir().unwrap();
        let dest = root.path().join("apps").join("demo");
        // Source does not exist -> validation/copy fails.
        let missing = root.path().join("missing-src");
        assert!(SkillService::replace_dest_with_copy(&missing, &dest, "demo").is_err());
        let parent = root.path().join("apps");
        if parent.exists() {
            assert!(
                entries(&parent).is_empty(),
                "staging dir leaked: {:?}",
                entries(&parent)
            );
        }

        // Successful copy leaves only the destination.
        let src = root.path().join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("SKILL.md"), "x").unwrap();
        SkillService::replace_dest_with_copy(&src, &dest, "demo").unwrap();
        assert_eq!(entries(&parent), vec!["demo".to_string()]);
        assert!(dest.join("SKILL.md").exists());
    }
}
