//! v27 → v28: session annotations (AG-11) and the subagent / slash-command
//! libraries (AG-06, AG-07). Only new tables, so the step is idempotent.

use rusqlite::Connection;

use crate::database::Database;
use crate::error::AppError;

impl Database {
    pub(crate) fn migrate_v27_to_v28(conn: &Connection) -> Result<(), AppError> {
        Self::create_session_annotations_table(conn)?;
        Self::create_library_tables(conn)?;
        Ok(())
    }
}
