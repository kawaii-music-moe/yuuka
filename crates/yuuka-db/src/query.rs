//! SELECT の定型（準備 → 実行 → 行の写像 → エラー変換）をまとめた関数。
//!
//! 各ドメインの repo が `prepare` / `query_map` / `for row in rows` を書き写していたものを
//! ここへ集約する。読み取りクロージャ（`&Connection`）・書き込み Tx（`&Transaction`）の
//! どちらからも呼べる。

use rusqlite::{Connection, OptionalExtension, Params, Row};
use yuuka_core::DbError;

use crate::map_sqlite;

/// 全行を `map` で写像して返す（0 件は空の `Vec`）。
///
/// # Errors
/// SQL の準備・実行・行の写像の失敗時 [`DbError`]（[`map_sqlite`] で変換）。
pub fn query_all<T, P, F>(
    conn: &Connection,
    sql: &str,
    params: P,
    map: F,
) -> Result<Vec<T>, DbError>
where
    P: Params,
    F: FnMut(&Row<'_>) -> rusqlite::Result<T>,
{
    let mut stmt = conn.prepare(sql).map_err(map_sqlite)?;
    let rows = stmt.query_map(params, map).map_err(map_sqlite)?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(map_sqlite)
}

/// 先頭の 1 行を `map` で写像して返す（該当なしは `None`・2 行目以降は読まない）。
///
/// # Errors
/// SQL の準備・実行・行の写像の失敗時 [`DbError`]（[`map_sqlite`] で変換）。
pub fn query_opt<T, P, F>(
    conn: &Connection,
    sql: &str,
    params: P,
    map: F,
) -> Result<Option<T>, DbError>
where
    P: Params,
    F: FnOnce(&Row<'_>) -> rusqlite::Result<T>,
{
    conn.query_row(sql, params, map)
        .optional()
        .map_err(map_sqlite)
}

/// 該当する行が 1 行でもあるか（`SELECT 1 FROM ... WHERE ...` 形の存在確認）。
///
/// # Errors
/// SQL の準備・実行の失敗時 [`DbError`]（[`map_sqlite`] で変換）。
pub fn query_exists<P: Params>(conn: &Connection, sql: &str, params: P) -> Result<bool, DbError> {
    Ok(query_opt(conn, sql, params, |_| Ok(()))?.is_some())
}

/// 更新系 SQL を 1 文実行し、1 行以上変わったかを返す（`INSERT OR IGNORE`・`UPDATE`・`DELETE` 用）。
///
/// # Errors
/// SQL の準備・実行の失敗時 [`DbError`]（[`map_sqlite`] で変換）。
pub fn execute_changed<P: Params>(
    conn: &Connection,
    sql: &str,
    params: P,
) -> Result<bool, DbError> {
    Ok(conn.execute(sql, params).map_err(map_sqlite)? > 0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE t(id INTEGER PRIMARY KEY, name TEXT);
             INSERT INTO t(id, name) VALUES (1, 'a'), (2, 'b'), (3, NULL);",
        )
        .unwrap();
        c
    }

    #[test]
    fn query_all_maps_rows_in_order() {
        let c = conn();
        let ids = query_all(&c, "SELECT id FROM t ORDER BY id DESC", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap();
        assert_eq!(ids, [3, 2, 1]);
        let none = query_all(&c, "SELECT id FROM t WHERE id > ?1", params![9], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn query_opt_reads_only_the_first_row() {
        let c = conn();
        let sql = "SELECT name FROM t WHERE id >= ?1 ORDER BY id";
        // 3 行目の name は NULL だが、先頭行しか写像しないので失敗しない。
        let first = query_opt(&c, sql, params![1], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(first.as_deref(), Some("a"));
        let none = query_opt(&c, sql, params![9], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(none, None);
    }

    #[test]
    fn query_exists_and_execute_changed_report_matches() {
        let c = conn();
        let exists = |id: i64| query_exists(&c, "SELECT 1 FROM t WHERE id = ?1", [id]).unwrap();
        assert!(exists(3));
        assert!(!exists(9));
        let delete = |id: i64| execute_changed(&c, "DELETE FROM t WHERE id = ?1", [id]).unwrap();
        assert!(delete(3));
        assert!(!delete(3));
        assert!(!exists(3));
    }

    #[test]
    fn mapping_and_sql_failures_become_db_error() {
        let c = conn();
        let map = |r: &Row<'_>| r.get::<_, String>(0);
        assert!(query_all(&c, "SELECT name FROM t", [], map).is_err());
        assert!(query_opt(&c, "SELECT name FROM t WHERE id = 3", [], map).is_err());
        assert!(query_all(&c, "SELECT x FROM missing", [], map).is_err());
    }
}
