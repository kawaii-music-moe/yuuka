//! 更新の前の確認（`yuuka upgrade-check`）。この版のマイグレーションで、今の DB のデータが減らないかを調べる。
//!
//! 本物の DB には書かない。[`crate::snapshot`] で一貫したコピーを作業ディレクトリに作り、コピーの表・列・行数を
//! 数えてから、サーバーの起動と同じ [`crate::run_migrations`] をコピーに当てて、もう一度数える。前後を比べて、
//! 消える表・行の減る表・消える列（値の入っているもの）を返す。コピーは最後に消す。
//!
//! 稼働中の DB でも使える（スナップショットは読み取りトランザクション 1 本で取る）。マイグレーションが
//! 当てる変更だけを見る。起動の後に定期ジョブが消すもの（保存期間を過ぎた記録など）は対象外。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use yuuka_core::DbError;

use crate::map_sqlite;

/// refinery の履歴の表。比較には入れない。
const HISTORY_TABLE: &str = "refinery_schema_history";

/// 確かめた結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// DB がこの版より新しい（この版では開けない）。何も当てていない。
    DbIsNewer {
        /// DB のスキーマの版。
        current: i32,
        /// この版が知っている最新のスキーマの版。
        latest: i32,
    },
    /// コピーにマイグレーションを当てて比べた。
    Checked(Report),
}

/// コピーにマイグレーションを当てた前後の比較。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    /// 当てる前のスキーマの版（履歴の無い、Rust 化より前の DB は `None`）。
    pub current: Option<i32>,
    /// 当てた後のスキーマの版。
    pub latest: i32,
    /// 当てたマイグレーション（`V57__name` の形・古い順）。
    pub applied: Vec<String>,
    /// 消える表と、その行数。
    pub dropped_tables: Vec<(String, i64)>,
    /// 行の減る表（表・前・後）。
    pub shrunk_tables: Vec<(String, i64, i64)>,
    /// 消える列と、値（NULL 以外）の入っている行数。
    pub dropped_columns: Vec<(String, String, i64)>,
    /// 増える表。
    pub added_tables: Vec<String>,
    /// 当てた後の外部キーの違反の数（`PRAGMA foreign_key_check`）。
    pub foreign_key_violations: i64,
}

impl Report {
    /// 入っていたデータが 1 件でも消えるか。行の無い表や、値の無い列が消えるだけなら消えない扱い。
    #[must_use]
    pub fn loses_data(&self) -> bool {
        self.dropped_tables.iter().any(|(_, rows)| *rows > 0)
            || !self.shrunk_tables.is_empty()
            || self
                .dropped_columns
                .iter()
                .any(|(_, _, values)| *values > 0)
    }
}

/// 1 つの表の数。
#[derive(Debug, Clone, Default)]
struct TableStats {
    rows: i64,
    /// 列と、値（NULL 以外）の入っている行数。
    columns: BTreeMap<String, i64>,
}

/// `db` のコピーを `work_dir` に作り、この版のマイグレーションを当てて前後を比べる。
///
/// # Errors
/// コピー・数える・マイグレーションのどれかに失敗したとき。マイグレーションの失敗は、そのまま
/// サーバーを起動しても同じように失敗することを意味する。
pub fn check(db: &Path, work_dir: &Path) -> Result<Outcome, DbError> {
    if !db.is_file() {
        return Err(DbError::Operation(format!(
            "DB がありません: {}",
            db.display()
        )));
    }
    let copy = WorkCopy::new(work_dir.join(format!(".upgrade-check-{}.db", std::process::id())));
    crate::snapshot(db, &copy.0)?;
    check_copy(&copy.0)
}

/// コピー（消してよいファイル）に当てて比べる。
fn check_copy(path: &Path) -> Result<Outcome, DbError> {
    let latest = crate::schema::latest_version();
    let mut conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(map_sqlite)?;
    // サーバーの writer と同じ条件（外部キー有効）で当てる。CASCADE で消える行も数えるため。
    conn.execute_batch("PRAGMA foreign_keys=ON;")
        .map_err(map_sqlite)?;

    let before_history = history(&conn)?;
    let current = before_history.keys().max().copied();
    if let Some(current) = current.filter(|v| *v > latest) {
        return Ok(Outcome::DbIsNewer { current, latest });
    }
    let before = stats(&conn)?;
    crate::run_migrations(&mut conn)?;
    let after = stats(&conn)?;
    let after_history = history(&conn)?;

    let mut report = Report {
        current,
        latest: after_history.keys().max().copied().unwrap_or(latest),
        applied: after_history
            .iter()
            .filter(|(v, _)| !before_history.contains_key(v))
            .map(|(v, name)| format!("V{v}__{name}"))
            .collect(),
        foreign_key_violations: conn
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .map_err(map_sqlite)?,
        ..Report::default()
    };
    for (table, old) in &before {
        let Some(new) = after.get(table) else {
            report.dropped_tables.push((table.clone(), old.rows));
            continue;
        };
        if new.rows < old.rows {
            report
                .shrunk_tables
                .push((table.clone(), old.rows, new.rows));
        }
        for (column, values) in &old.columns {
            if !new.columns.contains_key(column) {
                report
                    .dropped_columns
                    .push((table.clone(), column.clone(), *values));
            }
        }
    }
    report.added_tables = after
        .keys()
        .filter(|t| !before.contains_key(*t))
        .cloned()
        .collect();
    Ok(Outcome::Checked(report))
}

/// 当たっているマイグレーション（版 → 名前）。履歴の表が無ければ空。
fn history(conn: &Connection) -> Result<BTreeMap<i32, String>, DbError> {
    let exists: bool = conn
        .query_row(
            "SELECT count(*) > 0 FROM sqlite_schema WHERE type = 'table' AND name = ?1",
            [HISTORY_TABLE],
            |r| r.get(0),
        )
        .map_err(map_sqlite)?;
    if !exists {
        return Ok(BTreeMap::new());
    }
    let mut stmt = conn
        .prepare(&format!("SELECT version, name FROM {HISTORY_TABLE}"))
        .map_err(map_sqlite)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(map_sqlite)?;
    rows.collect::<Result<_, _>>().map_err(map_sqlite)
}

/// 利用者のデータの入る表ごとの数。SQLite の内部の表・仮想表の裏の表（shadow）・履歴は数えない。
fn stats(conn: &Connection) -> Result<BTreeMap<String, TableStats>, DbError> {
    let mut stmt = conn
        .prepare(
            "SELECT name FROM pragma_table_list \
             WHERE schema = 'main' AND type IN ('table', 'virtual') \
               AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' AND name <> ?1 \
             ORDER BY name",
        )
        .map_err(map_sqlite)?;
    let tables: Vec<String> = stmt
        .query_map([HISTORY_TABLE], |r| r.get(0))
        .map_err(map_sqlite)?
        .collect::<Result<_, _>>()
        .map_err(map_sqlite)?;
    let mut out = BTreeMap::new();
    for table in tables {
        let columns = column_names(conn, &table)?;
        // 表ごとに 1 回だけ読む: count(*) と、列ごとの count(列)。
        let mut select = String::from("SELECT count(*)");
        for c in &columns {
            select.push_str(&format!(", count({})", quote_ident(c)));
        }
        select.push_str(&format!(" FROM {}", quote_ident(&table)));
        let counted = conn.query_row(&select, [], |r| {
            let rows: i64 = r.get(0)?;
            let mut values = BTreeMap::new();
            for (i, c) in columns.iter().enumerate() {
                values.insert(c.clone(), r.get::<_, i64>(i + 1)?);
            }
            Ok(TableStats {
                rows,
                columns: values,
            })
        });
        match counted {
            Ok(s) => {
                out.insert(table, s);
            }
            // 読めない仮想表（この接続に無いモジュール）は比べられないので外す。普通の表は読めるはず。
            Err(e) if is_virtual(conn, &table)? => {
                tracing::warn!(table = %table, error = %e, "仮想表を数えられないため比較から外します");
            }
            Err(e) => return Err(map_sqlite(e)),
        }
    }
    Ok(out)
}

fn column_names(conn: &Connection, table: &str) -> Result<Vec<String>, DbError> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")
        .map_err(map_sqlite)?;
    let names = stmt
        .query_map([table], |r| r.get(0))
        .map_err(map_sqlite)?
        .collect::<Result<_, _>>()
        .map_err(map_sqlite)?;
    Ok(names)
}

fn is_virtual(conn: &Connection, table: &str) -> Result<bool, DbError> {
    conn.query_row(
        "SELECT count(*) > 0 FROM pragma_table_list WHERE schema = 'main' AND name = ?1 AND type = 'virtual'",
        [table],
        |r| r.get(0),
    )
    .map_err(map_sqlite)
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// 作業用のコピー。終わったら（失敗しても）消す。
struct WorkCopy(PathBuf);

impl WorkCopy {
    fn new(path: PathBuf) -> Self {
        let copy = Self(path);
        // 前回が強制終了して残したものがあれば消す（snapshot は既存のファイルに書かない）。
        copy.remove();
        copy
    }

    fn remove(&self) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut p = self.0.clone().into_os_string();
            p.push(suffix);
            let _ = std::fs::remove_file(PathBuf::from(p));
        }
    }
}

impl Drop for WorkCopy {
    fn drop(&mut self) {
        self.remove();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    /// `version` まで当てた DB をファイルに作る。
    fn db_at(dir: &Path, version: i32, seed: &str) -> PathBuf {
        let path = dir.join("yuuka.db");
        let mut conn = Connection::open(&path).unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        if version == crate::schema::latest_version() {
            crate::run_migrations(&mut conn).unwrap();
        } else {
            crate::schema::migrate_to(&mut conn, version);
        }
        conn.execute_batch(seed).unwrap();
        path
    }

    fn checked(outcome: Outcome) -> Report {
        match outcome {
            Outcome::Checked(r) => r,
            other @ Outcome::DbIsNewer { .. } => panic!("unexpected: {other:?}"),
        }
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.unwrap().file_name().into_string().ok())
            .filter(|n| n.starts_with(".upgrade-check-"))
            .collect()
    }

    #[test]
    fn up_to_date_db_loses_nothing_and_is_left_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let latest = crate::schema::latest_version();
        let db = db_at(dir.path(), latest, "");
        let before = std::fs::read(&db).unwrap();

        let report = checked(check(&db, dir.path()).unwrap());
        assert_eq!(report.current, Some(latest));
        assert_eq!(report.latest, latest);
        assert!(report.applied.is_empty());
        assert!(!report.loses_data());
        assert_eq!(std::fs::read(&db).unwrap(), before);
        assert!(leftovers(dir.path()).is_empty());
    }

    #[test]
    fn reports_rows_and_columns_that_v25_throws_away() {
        // V25 は sk-account に紐付いていない利用者を、所有データごと消す。
        let dir = tempfile::tempdir().unwrap();
        let db = db_at(
            dir.path(),
            24,
            "INSERT INTO users(discord_id,username,password_hash,salt,sk_account_id)
               VALUES('kept','k','h','s','sk-1'), ('lost','l','h','s',NULL);
             INSERT INTO todos(user_id,title) VALUES('kept','a'), ('lost','b');",
        );

        let report = checked(check(&db, dir.path()).unwrap());
        assert_eq!(report.current, Some(24));
        assert!(report.applied.iter().any(|m| m.starts_with("V25__")));
        assert!(report.loses_data());
        assert!(report.shrunk_tables.contains(&("todos".to_owned(), 2, 1)));
        assert!(report
            .dropped_columns
            .iter()
            .any(|(t, c, n)| t == "users" && c == "password_hash" && *n == 2));
        // 本物の DB はそのまま（V24 のまま）。
        let conn = Connection::open(&db).unwrap();
        let n: i64 = conn
            .query_row("SELECT count(*) FROM users", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
        assert!(leftovers(dir.path()).is_empty());
    }

    #[test]
    fn dropping_an_empty_table_is_not_data_loss() {
        // V47 は利用者ごとの声（client_voices）を表ごと捨てる。行が無ければ失うものは無い。
        let dir = tempfile::tempdir().unwrap();
        let db = db_at(dir.path(), 46, "");
        let report = checked(check(&db, dir.path()).unwrap());
        assert!(report.applied.iter().any(|m| m.starts_with("V47__")));
        assert!(report
            .dropped_tables
            .contains(&("client_voices".to_owned(), 0)));
        assert!(report.added_tables.contains(&"bot_voices".to_owned()));
        assert!(!report.loses_data());
    }

    #[test]
    fn refuses_a_db_newer_than_this_build() {
        let dir = tempfile::tempdir().unwrap();
        let latest = crate::schema::latest_version();
        let db = db_at(
            dir.path(),
            latest,
            &format!(
                "INSERT INTO {HISTORY_TABLE}(version,name,applied_on,checksum)
                 VALUES({},'future','2027-01-01T00:00:00Z','0');",
                latest + 1
            ),
        );
        assert_eq!(
            check(&db, dir.path()).unwrap(),
            Outcome::DbIsNewer {
                current: latest + 1,
                latest
            }
        );
        assert!(leftovers(dir.path()).is_empty());
    }

    #[test]
    fn missing_db_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(check(&dir.path().join("none.db"), dir.path()).is_err());
    }
}
