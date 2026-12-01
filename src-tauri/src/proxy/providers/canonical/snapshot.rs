//! 桥接输出的字节快照（REF-13 PR 4）。
//!
//! PR 2–4 的对照测试曾逐字节比较旧实现与规范化路径。旧实现删除后，这些语料的
//! 规范化输出改由快照固定：每个用例的全部变体输出（不同配置、切块大小、末尾传输
//! 错误…）依次喂进 SHA-256，`tests/fixtures/bridge_parity/<suite>.json` 保存
//! `用例 → 摘要`。快照是在旧实现仍在、且新旧输出逐字节相同时生成的，所以它们
//! 等价于继续和旧实现比较。
//!
//! 有意改变输出时用 `UPDATE_GOLDEN=1 cargo test --lib parity` 重新生成。

use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;

thread_local! {
    static CURRENT: std::cell::RefCell<Option<Snapshot>> = const { std::cell::RefCell::new(None) };
}

/// 一个测试函数的快照：创建时开始记录，正常结束（未 panic）时比较
pub(super) struct Guard;

impl Guard {
    pub(super) fn begin(suite: &'static str) -> Self {
        CURRENT.with(|current| *current.borrow_mut() = Some(Snapshot::new(suite)));
        Guard
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let snapshot = CURRENT.with(|current| current.borrow_mut().take());
        if let Some(snapshot) = snapshot {
            if !std::thread::panicking() {
                snapshot.finish();
            }
        }
    }
}

/// 把一份输出计入当前测试的快照
pub(super) fn record(case: &str, output: &str) {
    CURRENT.with(|current| {
        current
            .borrow_mut()
            .as_mut()
            .expect("snapshot::Guard::begin not called")
            .check(case, output)
    });
}

pub(super) struct Snapshot {
    suite: &'static str,
    hashers: BTreeMap<String, Sha256>,
}

impl Snapshot {
    pub(super) fn new(suite: &'static str) -> Self {
        Self {
            suite,
            hashers: BTreeMap::new(),
        }
    }

    /// 把一个用例的一份输出计入摘要。路径形式的用例名只保留文件名。
    pub(super) fn check(&mut self, case: &str, output: &str) {
        let case = case.rsplit(['/', '\\']).next().unwrap_or(case);
        // 审阅快照变更时用 `BRIDGE_DUMP_DIR=<dir>` 把明文输出写出来，前后两次 diff
        if let Some(dir) = std::env::var_os("BRIDGE_DUMP_DIR") {
            use std::io::Write;
            let dir = PathBuf::from(dir).join(self.suite);
            std::fs::create_dir_all(&dir).unwrap();
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join(format!("{}.txt", case.replace([' ', '#'], "_"))))
                .unwrap();
            writeln!(file, "{output}").unwrap();
        }
        let hasher = self.hashers.entry(case.to_string()).or_default();
        hasher.update((output.len() as u64).to_le_bytes());
        hasher.update(output.as_bytes());
    }

    fn path(&self) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/bridge_parity")
            .join(format!("{}.json", self.suite))
    }

    /// 与已保存的快照比较（`UPDATE_GOLDEN=1` 时改为写入）
    pub(super) fn finish(self) {
        let path = self.path();
        let actual: BTreeMap<String, String> = self
            .hashers
            .into_iter()
            .map(|(case, hasher)| (case, format!("{:x}", hasher.finalize())))
            .collect();
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut text = serde_json::to_string_pretty(&actual).unwrap();
            text.push('\n');
            std::fs::write(&path, text).unwrap();
            return;
        }
        let expected: BTreeMap<String, String> = serde_json::from_str(
            &std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("missing snapshot {}: {e}", path.display())),
        )
        .unwrap();
        let changed: Vec<&String> = actual
            .keys()
            .chain(expected.keys())
            .filter(|case| actual.get(*case) != expected.get(*case))
            .collect();
        assert!(
            changed.is_empty(),
            "{} bridge output(s) changed in {} (run with UPDATE_GOLDEN=1 if intended): {changed:?}",
            changed.len(),
            self.suite
        );
    }
}
