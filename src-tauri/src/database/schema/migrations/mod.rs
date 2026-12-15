//! 按版本拆分的 Schema 迁移。
//!
//! 每个 `vNN.rs` 负责从 v(NN-1) 迁移到 vNN，并保留当时的历史 DDL。新增迁移时：
//! 新建一个 `vNN.rs`，在 [`MIGRATIONS`] 末尾追加一项，并递增 `SCHEMA_VERSION`。

mod v01;
mod v02;
mod v03;
mod v04;
mod v05;
mod v06;
mod v07;
mod v08;
mod v09;
mod v10;
mod v11;
mod v12;
mod v13;
mod v14;
mod v15;
mod v16;
mod v17;
mod v18;

use crate::database::Database;
use crate::error::AppError;
use rusqlite::Connection;

pub(super) type MigrationFn = fn(&Connection) -> Result<(), AppError>;

/// 一个迁移步骤：从 `from_version` 迁移到 `from_version + 1`。
pub(super) struct Migration {
    pub(super) from_version: i32,
    pub(super) description: &'static str,
    pub(super) run: MigrationFn,
}

/// 迁移注册表，按 `from_version` 连续递增排列（下标即起始版本）。
pub(super) static MIGRATIONS: &[Migration] = &[
    Migration {
        from_version: 0,
        description: "检测到 user_version=0，迁移到 1（补齐缺失列并设置版本）",
        run: Database::migrate_v0_to_v1,
    },
    Migration {
        from_version: 1,
        description: "迁移数据库从 v1 到 v2（添加使用统计表和完整字段，重构 skills 表）",
        run: Database::migrate_v1_to_v2,
    },
    Migration {
        from_version: 2,
        description: "迁移数据库从 v2 到 v3（Skills 统一管理架构）",
        run: Database::migrate_v2_to_v3,
    },
    Migration {
        from_version: 3,
        description: "迁移数据库从 v3 到 v4（OpenCode 支持）",
        run: Database::migrate_v3_to_v4,
    },
    Migration {
        from_version: 4,
        description: "迁移数据库从 v4 到 v5（计费模式支持）",
        run: Database::migrate_v4_to_v5,
    },
    Migration {
        from_version: 5,
        description: "迁移数据库从 v5 到 v6（使用量聚合表 + Copilot 模板类型统一）",
        run: Database::migrate_v5_to_v6,
    },
    Migration {
        from_version: 6,
        description: "迁移数据库从 v6 到 v7（Skills 更新检测支持）",
        run: Database::migrate_v6_to_v7,
    },
    Migration {
        from_version: 7,
        description: "迁移数据库从 v7 到 v8（会话日志使用追踪 + 修正模型定价）",
        run: Database::migrate_v7_to_v8,
    },
    Migration {
        from_version: 8,
        description: "迁移数据库从 v8 到 v9（全面补充模型定价）",
        run: Database::migrate_v8_to_v9,
    },
    Migration {
        from_version: 9,
        description: "迁移数据库从 v9 到 v10（添加 Hermes Agent 支持）",
        run: Database::migrate_v9_to_v10,
    },
    Migration {
        from_version: 10,
        description: "迁移数据库从 v10 到 v11（usage_daily_rollups 保留 request_model 维度）",
        run: Database::migrate_v10_to_v11,
    },
    Migration {
        from_version: 11,
        description: "迁移数据库从 v11 到 v12（添加项目 Profiles 表）",
        run: Database::migrate_v11_to_v12,
    },
    Migration {
        from_version: 12,
        description: "迁移数据库从 v12 到 v13（记录输入 token 缓存语义）",
        run: Database::migrate_v12_to_v13,
    },
    Migration {
        from_version: 13,
        description: "迁移数据库从 v13 到 v14（添加 Grok Build 代理配置）",
        run: Database::migrate_v13_to_v14,
    },
    Migration {
        from_version: 14,
        description: "迁移数据库从 v14 到 v15（Skills/MCP 添加 Grok Build 支持）",
        run: Database::migrate_v14_to_v15,
    },
    Migration {
        from_version: 15,
        description: "迁移数据库从 v15 到 v16（模型定价 ID 统一为规范化小写形式）",
        run: Database::migrate_v15_to_v16,
    },
    Migration {
        from_version: 16,
        description: "迁移数据库从 v16 到 v17（会话用量同步按字节偏移记录游标）",
        run: Database::migrate_v16_to_v17,
    },
    Migration {
        from_version: 17,
        description: "迁移数据库从 v17 到 v18（重算回填多计的 Grok Build 缓存输入成本）",
        run: Database::migrate_v17_to_v18,
    },
];

/// 查找从 `version` 出发的迁移步骤。
pub(super) fn find(version: i32) -> Option<&'static Migration> {
    usize::try_from(version)
        .ok()
        .and_then(|index| MIGRATIONS.get(index))
        .filter(|migration| migration.from_version == version)
}
