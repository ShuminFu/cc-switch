//! Downloading skill repositories and sanitising source/install names.

use super::*;

impl SkillService {
    /// 校验并规范化技能源路径（允许多级目录），拒绝路径穿越和绝对路径
    pub(crate) fn sanitize_skill_source_path(raw: &str) -> Option<PathBuf> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }

        let mut normalized = PathBuf::new();
        let mut has_component = false;

        for component in Path::new(trimmed).components() {
            match component {
                Component::Normal(name) => {
                    let segment = name.to_string_lossy().trim().to_string();
                    if segment.is_empty() || segment == "." || segment == ".." {
                        return None;
                    }
                    normalized.push(segment);
                    has_component = true;
                }
                Component::CurDir
                | Component::ParentDir
                | Component::RootDir
                | Component::Prefix(_) => {
                    return None;
                }
            }
        }

        has_component.then_some(normalized)
    }

    /// 校验并规范化安装目录名（最终落盘目录名，仅单段）
    pub(crate) fn sanitize_install_name(raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }

        let path = Path::new(trimmed);
        let mut components = path.components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(name)), None) => {
                let normalized = name.to_string_lossy().trim().to_string();
                if normalized.is_empty()
                    || normalized == "."
                    || normalized == ".."
                    || normalized.starts_with('.')
                {
                    None
                } else {
                    Some(normalized)
                }
            }
            _ => None,
        }
    }

    /// 下载仓库
    ///
    /// 每个分支尝试都使用独立的临时目录：失败的尝试不会把残留文件带入下一次尝试，
    /// 且在超时/取消（future 被 drop）时 `TempDir` 会自动清理。成功时返回目录守卫
    /// （`TempDir`），调用方持有期间目录存在，任何返回路径（含错误）都会自动删除。
    pub(crate) async fn download_repo(
        &self,
        repo: &SkillRepo,
    ) -> Result<(tempfile::TempDir, String)> {
        let mut branches = Vec::new();
        if !repo.branch.is_empty() && !repo.branch.eq_ignore_ascii_case("HEAD") {
            branches.push(repo.branch.as_str());
        }
        if !branches.contains(&"main") {
            branches.push("main");
        }
        if !branches.contains(&"master") {
            branches.push("master");
        }

        let mut last_error = None;
        for branch in branches {
            let url = format!(
                "https://github.com/{}/{}/archive/refs/heads/{}.zip",
                repo.owner, repo.name, branch
            );

            let temp_dir = tempfile::tempdir()?;
            match self.download_and_extract(&url, temp_dir.path()).await {
                Ok(_) => {
                    return Ok((temp_dir, branch.to_string()));
                }
                Err(e) => {
                    last_error = Some(e);
                    continue;
                }
            }
        }

        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("所有分支下载失败")))
    }

    /// 下载并解压 ZIP
    pub(crate) async fn download_and_extract(&self, url: &str, dest: &Path) -> Result<()> {
        let client = crate::proxy::http_client::get();
        let mut response = client.get(url).send().await?;
        if !response.status().is_success() {
            let status = response.status().as_u16().to_string();
            return Err(anyhow::anyhow!(format_skill_error(
                "DOWNLOAD_FAILED",
                &[("status", &status)],
                match status.as_str() {
                    "403" => Some("http403"),
                    "404" => Some("http404"),
                    "429" => Some("http429"),
                    _ => Some("checkNetwork"),
                },
            )));
        }

        // 流式读取并限制下载体积，避免超大响应耗尽内存
        if response
            .content_length()
            .is_some_and(|len| len > ZipLimits::DEFAULT.max_download_bytes)
        {
            return Err(anyhow!("Skill archive is too large"));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if (bytes.len() + chunk.len()) as u64 > ZipLimits::DEFAULT.max_download_bytes {
                return Err(anyhow!("Skill archive is too large"));
            }
            bytes.extend_from_slice(&chunk);
        }

        let dest = dest.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
            if archive.is_empty() {
                return Err(anyhow::anyhow!(format_skill_error(
                    "EMPTY_ARCHIVE",
                    &[],
                    Some("checkRepoUrl"),
                )));
            }
            // GitHub 归档有一层 `<repo>-<branch>/` 根目录，需要剥离
            safe_extract_zip(&mut archive, &dest, true, &ZipLimits::DEFAULT)
        })
        .await
        .map_err(|e| anyhow!("Extraction task failed: {e}"))?
    }
}
