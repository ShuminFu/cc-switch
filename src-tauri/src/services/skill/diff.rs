//! Read-only per-file unified diff between an installed skill and the
//! repository version an update would install (CCS-412): shown when the
//! update stops with `SKILL_LOCAL_CHANGES`, next to "overwrite" and "keep".

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::Result;
use serde::Serialize;

use super::SkillService;

/// How one file differs between the installed copy and the update.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum SkillFileChange {
    /// Only in the installed copy (the update would remove it).
    LocalOnly,
    /// Only in the update (the update would add it).
    RemoteOnly,
    Modified,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SkillFileDiff {
    /// Path relative to the skill directory, `/`-separated.
    pub path: String,
    pub change: SkillFileChange,
    /// Unified diff (`--- installed` / `+++ update`); `None` for binary or
    /// oversized files.
    pub diff: Option<String>,
    pub binary: bool,
}

/// Files larger than this (either side) are reported without a diff body.
const MAX_DIFF_BYTES: usize = 512 * 1024;
/// Line-count product above which the quadratic LCS is skipped.
const MAX_LCS_CELLS: usize = 4_000_000;
const CONTEXT: usize = 3;

fn relative_files(dir: &Path) -> Result<BTreeSet<String>> {
    let mut files = Vec::new();
    if dir.exists() {
        SkillService::collect_files_for_hash(dir, dir, &mut files)?;
    }
    Ok(files
        .iter()
        .map(|f| {
            f.strip_prefix(dir)
                .unwrap_or(f)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect())
}

fn read_text(path: &Path) -> Option<Option<String>> {
    // Some(Some(text)) = text, Some(None) = binary/too large, None = missing
    let bytes = fs::read(path).ok()?;
    if bytes.len() > MAX_DIFF_BYTES || bytes.contains(&0) {
        return Some(None);
    }
    Some(String::from_utf8(bytes).ok())
}

/// Per-file differences between `installed` and `update`; identical files
/// are omitted. Hidden files are skipped, like the content hash does.
pub fn diff_skill_dirs(installed: &Path, update: &Path) -> Result<Vec<SkillFileDiff>> {
    let local = relative_files(installed)?;
    let remote = relative_files(update)?;
    let mut out = Vec::new();
    for path in local.union(&remote) {
        let change = match (local.contains(path), remote.contains(path)) {
            (true, false) => SkillFileChange::LocalOnly,
            (false, true) => SkillFileChange::RemoteOnly,
            _ => SkillFileChange::Modified,
        };
        let old = local
            .contains(path)
            .then(|| read_text(&installed.join(path)))
            .flatten();
        let new = remote
            .contains(path)
            .then(|| read_text(&update.join(path)))
            .flatten();
        if change == SkillFileChange::Modified {
            let same = match (fs::read(installed.join(path)), fs::read(update.join(path))) {
                (Ok(a), Ok(b)) => a == b,
                _ => false,
            };
            if same {
                continue;
            }
        }
        let binary = matches!(old, Some(None)) || matches!(new, Some(None));
        let diff = if binary {
            None
        } else {
            let old_text = old.flatten().unwrap_or_default();
            let new_text = new.flatten().unwrap_or_default();
            unified_diff(&old_text, &new_text, "installed", "update")
        };
        out.push(SkillFileDiff {
            path: path.clone(),
            change,
            diff,
            binary,
        });
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Equal,
    Delete,
    Insert,
}

/// Line edit script via LCS; `None` when the inputs are too large.
fn line_ops<'a>(a: &[&'a str], b: &[&'a str]) -> Option<Vec<(Op, &'a str)>> {
    // Trim the common prefix / suffix first: typical edits are small.
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let am = &a[prefix..a.len() - suffix];
    let bm = &b[prefix..b.len() - suffix];
    let (n, m) = (am.len(), bm.len());
    if n.saturating_mul(m) > MAX_LCS_CELLS {
        return None;
    }
    let mut lcs = vec![0u32; (n + 1) * (m + 1)];
    let idx = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[idx(i, j)] = if am[i] == bm[j] {
                lcs[idx(i + 1, j + 1)] + 1
            } else {
                lcs[idx(i + 1, j)].max(lcs[idx(i, j + 1)])
            };
        }
    }
    let mut ops: Vec<(Op, &str)> = a[..prefix].iter().map(|l| (Op::Equal, *l)).collect();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if am[i] == bm[j] {
            ops.push((Op::Equal, am[i]));
            i += 1;
            j += 1;
        } else if lcs[idx(i + 1, j)] >= lcs[idx(i, j + 1)] {
            ops.push((Op::Delete, am[i]));
            i += 1;
        } else {
            ops.push((Op::Insert, bm[j]));
            j += 1;
        }
    }
    ops.extend(am[i..].iter().map(|l| (Op::Delete, *l)));
    ops.extend(bm[j..].iter().map(|l| (Op::Insert, *l)));
    ops.extend(a[a.len() - suffix..].iter().map(|l| (Op::Equal, *l)));
    Some(ops)
}

/// Unified diff of two texts with 3 lines of context; `None` when the inputs
/// are too large to diff, `Some("")` when they are equal.
pub fn unified_diff(old: &str, new: &str, old_label: &str, new_label: &str) -> Option<String> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let ops = line_ops(&a, &b)?;
    if ops.iter().all(|(op, _)| *op == Op::Equal) {
        return Some(String::new());
    }

    // Line numbers (0-based) of each op in a and b before it is applied.
    let mut positions = Vec::with_capacity(ops.len());
    let (mut ai, mut bi) = (0usize, 0usize);
    for (op, _) in &ops {
        positions.push((ai, bi));
        match op {
            Op::Equal => {
                ai += 1;
                bi += 1;
            }
            Op::Delete => ai += 1,
            Op::Insert => bi += 1,
        }
    }

    let changed: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, (op, _))| *op != Op::Equal)
        .map(|(k, _)| k)
        .collect();
    // Group changes whose context windows touch into hunks.
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for &k in &changed {
        let start = k.saturating_sub(CONTEXT);
        let end = (k + CONTEXT + 1).min(ops.len());
        match hunks.last_mut() {
            Some(last) if start <= last.1 => last.1 = end,
            _ => hunks.push((start, end)),
        }
    }

    let mut out = format!("--- {old_label}\n+++ {new_label}\n");
    for (start, end) in hunks {
        let (a_start, b_start) = positions[start];
        let a_len = ops[start..end]
            .iter()
            .filter(|(op, _)| *op != Op::Insert)
            .count();
        let b_len = ops[start..end]
            .iter()
            .filter(|(op, _)| *op != Op::Delete)
            .count();
        let a_from = if a_len == 0 { a_start } else { a_start + 1 };
        let b_from = if b_len == 0 { b_start } else { b_start + 1 };
        out.push_str(&format!("@@ -{a_from},{a_len} +{b_from},{b_len} @@\n"));
        for (op, line) in &ops[start..end] {
            let sign = match op {
                Op::Equal => ' ',
                Op::Delete => '-',
                Op::Insert => '+',
            };
            out.push(sign);
            out.push_str(line);
            out.push('\n');
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_diff_marks_changed_lines_with_context() {
        let old = "a\nb\nc\nd\ne\nf\ng\nh\n";
        let new = "a\nb\nc\nD\ne\nf\ng\nh\ni\n";
        let diff = unified_diff(old, new, "installed", "update").unwrap();
        assert_eq!(
            diff,
            "--- installed\n+++ update\n@@ -1,8 +1,9 @@\n a\n b\n c\n-d\n+D\n e\n f\n g\n h\n+i\n"
        );
    }

    #[test]
    fn unified_diff_splits_distant_changes_into_hunks() {
        let old: String = (1..=20).map(|i| format!("{i}\n")).collect();
        let new = old.replace("2\n", "two\n").replace("19\n", "nineteen\n");
        let diff = unified_diff(&old, &new, "a", "b").unwrap();
        assert_eq!(diff.matches("@@ -").count(), 2, "{diff}");
        assert!(diff.contains("-2\n+two\n"), "{diff}");
        assert!(diff.contains("-19\n+nineteen\n"), "{diff}");
    }

    #[test]
    fn unified_diff_of_equal_texts_is_empty() {
        assert_eq!(unified_diff("x\n", "x\n", "a", "b").unwrap(), "");
    }

    #[test]
    fn unified_diff_new_and_deleted_file() {
        let added = unified_diff("", "x\ny\n", "a", "b").unwrap();
        assert!(added.contains("@@ -0,0 +1,2 @@\n+x\n+y\n"), "{added}");
        let removed = unified_diff("x\n", "", "a", "b").unwrap();
        assert!(removed.contains("@@ -1,1 +0,0 @@\n-x\n"), "{removed}");
    }

    #[test]
    fn diff_skill_dirs_reports_modified_added_removed_and_binary() {
        let installed = tempfile::tempdir().unwrap();
        let update = tempfile::tempdir().unwrap();
        fs::write(installed.path().join("SKILL.md"), "# s\nlocal edit\n").unwrap();
        fs::write(update.path().join("SKILL.md"), "# s\nupstream\n").unwrap();
        fs::write(installed.path().join("same.txt"), "x\n").unwrap();
        fs::write(update.path().join("same.txt"), "x\n").unwrap();
        fs::write(installed.path().join("notes.md"), "mine\n").unwrap();
        fs::create_dir_all(update.path().join("scripts")).unwrap();
        fs::write(update.path().join("scripts/run.sh"), "echo hi\n").unwrap();
        fs::write(installed.path().join("logo.bin"), [0u8, 1, 2]).unwrap();
        fs::write(update.path().join("logo.bin"), [0u8, 1, 3]).unwrap();
        fs::write(installed.path().join(".hidden"), "ignored").unwrap();

        let diffs = diff_skill_dirs(installed.path(), update.path()).unwrap();
        let paths: Vec<&str> = diffs.iter().map(|d| d.path.as_str()).collect();
        assert_eq!(
            paths,
            ["SKILL.md", "logo.bin", "notes.md", "scripts/run.sh"]
        );

        let skill_md = &diffs[0];
        assert_eq!(skill_md.change, SkillFileChange::Modified);
        let body = skill_md.diff.as_deref().unwrap();
        assert!(body.contains("-local edit\n+upstream\n"), "{body}");

        assert!(diffs[1].binary && diffs[1].diff.is_none());
        assert_eq!(diffs[2].change, SkillFileChange::LocalOnly);
        assert!(diffs[2].diff.as_deref().unwrap().contains("-mine\n"));
        assert_eq!(diffs[3].change, SkillFileChange::RemoteOnly);
        assert!(diffs[3].diff.as_deref().unwrap().contains("+echo hi\n"));
    }
}
