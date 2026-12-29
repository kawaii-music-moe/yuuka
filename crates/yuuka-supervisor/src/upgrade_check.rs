//! `yuuka upgrade-check` — 更新の前に、この版のマイグレーションで今の DB のデータが減らないかを確かめる。
//!
//! 新しい版の実行ファイルで、サービスを止めずに実行する（`deploy/prod/update.sh` が使う）。本物の DB には
//! 書かず、コピーに当てて比べる（[`yuuka_db::upgrade_check`]）。終了コードで結果を返す。

use std::fmt::Write as _;
use std::path::PathBuf;

use yuuka_db::upgrade_check::{Outcome, Report};

/// `yuuka upgrade-check` の使い方。
pub const USAGE: &str = "usage: yuuka upgrade-check [--db <DB のパス>] [--work-dir <作業ディレクトリ>]\n\
  --db        既定は config.yaml / 環境変数の DB_PATH\n\
  --work-dir  DB のコピーを一時的に置く場所（既定は DB と同じディレクトリ。DB と同じくらいの空きが要る）\n\
終了コード: 0 = データは減らない / 10 = 減るデータがある / 11 = DB がこの版より新しい / 1 = 確かめられない";

/// データは減らない。
pub const EXIT_SAFE: u8 = 0;
/// 減るデータがある（更新するなら、内容を読んで了承してから）。
pub const EXIT_LOSES_DATA: u8 = 10;
/// DB がこの版より新しい（この版では開けない）。
pub const EXIT_DB_IS_NEWER: u8 = 11;

/// 解決済みの実行条件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// 確かめる DB。
    pub db: PathBuf,
    /// コピーを置くディレクトリ。
    pub work_dir: PathBuf,
}

/// 引数を解釈する。`--db` が無ければ `default_db` を使う。
///
/// # Errors
/// 不明な引数・値の欠落のとき。
pub fn parse_args(args: &[String], default_db: PathBuf) -> Result<Options, String> {
    let (mut db, mut work_dir) = (None, None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let slot = match arg.as_str() {
            "--db" => &mut db,
            "--work-dir" => &mut work_dir,
            other => return Err(format!("不明な引数: {other}\n{USAGE}")),
        };
        let value = it
            .next()
            .ok_or_else(|| format!("{arg} に値がありません\n{USAGE}"))?;
        *slot = Some(PathBuf::from(value));
    }
    let db = db.unwrap_or(default_db);
    let work_dir = work_dir.unwrap_or_else(|| {
        db.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("."), PathBuf::from)
    });
    Ok(Options { db, work_dir })
}

/// 結果の終了コード。
#[must_use]
pub fn exit_code(outcome: &Outcome) -> u8 {
    match outcome {
        Outcome::DbIsNewer { .. } => EXIT_DB_IS_NEWER,
        Outcome::Checked(r) if r.loses_data() => EXIT_LOSES_DATA,
        Outcome::Checked(_) => EXIT_SAFE,
    }
}

/// 人が読む報告。
#[must_use]
pub fn render(opts: &Options, outcome: &Outcome) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "DB: {}", opts.db.display());
    match outcome {
        Outcome::DbIsNewer { current, latest } => {
            let _ = writeln!(
                out,
                "スキーマ: DB は V{current}、この版は V{latest} までです。"
            );
            let _ = writeln!(
                out,
                "結果: この DB はこの版より新しい版で使われています。この版では開けません（古い版へ戻すときは、その版の時点のバックアップを使います）。"
            );
        }
        Outcome::Checked(r) => render_report(&mut out, r),
    }
    out
}

fn render_report(out: &mut String, r: &Report) {
    let current = r.current.map_or_else(
        || "履歴なし（Rust 化より前の DB）".to_owned(),
        |v| format!("V{v}"),
    );
    let _ = writeln!(out, "スキーマ: {current} → V{}", r.latest);
    if r.applied.is_empty() {
        let _ = writeln!(out, "当たるマイグレーション: なし");
    } else {
        let _ = writeln!(out, "当たるマイグレーション:");
        for m in &r.applied {
            let _ = writeln!(out, "  {m}");
        }
    }
    for t in &r.added_tables {
        let _ = writeln!(out, "増える表: {t}");
    }
    for (t, rows) in &r.dropped_tables {
        let mark = if *rows > 0 { "!!" } else { "  " };
        let _ = writeln!(out, "{mark} 消える表: {t}（{rows} 行）");
    }
    for (t, before, after) in &r.shrunk_tables {
        let _ = writeln!(
            out,
            "!! 行が減る表: {t}（{before} → {after}・{} 行が消える）",
            before - after
        );
    }
    for (t, c, values) in &r.dropped_columns {
        let mark = if *values > 0 { "!!" } else { "  " };
        let _ = writeln!(out, "{mark} 消える列: {t}.{c}（値のある行 {values}）");
    }
    if r.foreign_key_violations > 0 {
        let _ = writeln!(
            out,
            "注意: 当てた後に外部キーの違反が {} 件あります。",
            r.foreign_key_violations
        );
    }
    if r.loses_data() {
        let _ = writeln!(
            out,
            "結果: この更新で、上の「!!」のデータが消えます。CHANGELOG の「更新時の注意」で意図した削除か確かめてください。"
        );
    } else {
        let _ = writeln!(out, "結果: この更新で消えるデータはありません。");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn defaults_follow_the_db_location() {
        let opts = parse_args(&[], PathBuf::from("data/yuuka.db")).unwrap();
        assert_eq!(opts.db, PathBuf::from("data/yuuka.db"));
        assert_eq!(opts.work_dir, PathBuf::from("data"));
        let bare = parse_args(&[], PathBuf::from("yuuka.db")).unwrap();
        assert_eq!(bare.work_dir, PathBuf::from("."));
    }

    #[test]
    fn flags_override_defaults_and_bad_input_is_rejected() {
        let opts = parse_args(
            &args(&["--work-dir", "/tmp/w", "--db", "/srv/y.db"]),
            PathBuf::from("data/yuuka.db"),
        )
        .unwrap();
        assert_eq!(opts.db, PathBuf::from("/srv/y.db"));
        assert_eq!(opts.work_dir, PathBuf::from("/tmp/w"));
        let db = PathBuf::from("data/yuuka.db");
        assert!(parse_args(&args(&["--db"]), db.clone()).is_err());
        assert!(parse_args(&args(&["--bogus"]), db).is_err());
    }

    #[test]
    fn exit_codes_and_report_mark_lost_data() {
        let opts = parse_args(&[], PathBuf::from("data/yuuka.db")).unwrap();
        let safe = Report {
            current: Some(56),
            latest: 57,
            applied: vec!["V57__x".to_owned()],
            dropped_tables: vec![("empty".to_owned(), 0)],
            ..Report::default()
        };
        assert_eq!(exit_code(&Outcome::Checked(safe.clone())), EXIT_SAFE);
        assert!(render(&opts, &Outcome::Checked(safe)).contains("消えるデータはありません"));

        let lossy = Report {
            current: Some(24),
            latest: 57,
            shrunk_tables: vec![("todos".to_owned(), 2, 1)],
            ..Report::default()
        };
        assert_eq!(exit_code(&Outcome::Checked(lossy.clone())), EXIT_LOSES_DATA);
        let text = render(&opts, &Outcome::Checked(lossy));
        assert!(text.contains("!! 行が減る表: todos（2 → 1・1 行が消える）"));

        let newer = Outcome::DbIsNewer {
            current: 58,
            latest: 57,
        };
        assert_eq!(exit_code(&newer), EXIT_DB_IS_NEWER);
        assert!(render(&opts, &newer).contains("この版では開けません"));
    }
}
