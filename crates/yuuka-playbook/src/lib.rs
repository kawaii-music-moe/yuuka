//! yuuka-playbook — playbook ドメイン（T1 fan-out・**参照実装は yuuka-todo**）:
//! Repo + wire DTO + route を縦に持つ。
//!
//! 凍結契約（core/types）は変更しない。DAG: `playbook → web, db, types, core`。
//! ルータは supervisor が共通レイヤ配下にマージする。
//!
//! スコープ = コア CRUD（list/save/delete、name キーの upsert）＋定期実行スケジュール
//! （schedules の CRUD/toggle）と実行履歴（runs）＋ cron 横断走査 [`cron`]（全ユーザーの有効
//! スケジュール列挙・run 記録・last_run 更新）。cron 式の due 判定と `executePlaybook` 本体は
//! 会話エンジンを持つ `yuuka-services` の `PlaybookScheduleService` が担う（本 crate は
//! 会話エンジン非依存を保つ）。route 層の cron 式の妥当性検証は `yuuka_core::cron_util::is_valid`（実行側と同じ parser）。

pub mod cron;
pub mod dto;
pub mod repo;
pub mod routes;
pub mod tools;

pub use routes::routes;
pub use tools::tools;

use std::path::Path;

use ts_rs::TS;

/// 本ドメインの wire DTO を `base_dir/generated/` へ生成する（xtask gen-types が呼ぶ）。
///
/// # Errors
/// ts-rs のシリアライズ／書き込み失敗時 [`ts_rs::ExportError`]。
pub fn export_bindings(base_dir: &Path) -> Result<(), ts_rs::ExportError> {
    let cfg = ts_rs::Config::new().with_out_dir(base_dir.to_path_buf());
    <dto::Playbook as TS>::export_all(&cfg)?;
    <dto::NewPlaybook as TS>::export_all(&cfg)?;
    <dto::PlaybookListData as TS>::export_all(&cfg)?;
    <dto::PlaybookData as TS>::export_all(&cfg)?;
    <dto::PlaybookSchedule as TS>::export_all(&cfg)?;
    <dto::PlaybookRun as TS>::export_all(&cfg)?;
    <dto::NewSchedule as TS>::export_all(&cfg)?;
    <dto::ToggleScheduleInput as TS>::export_all(&cfg)?;
    <dto::ScheduleIdInput as TS>::export_all(&cfg)?;
    <dto::ScheduleListData as TS>::export_all(&cfg)?;
    <dto::ScheduleData as TS>::export_all(&cfg)?;
    <dto::RunListData as TS>::export_all(&cfg)?;
    Ok(())
}

#[cfg(test)]
mod tests {

    use yuuka_test_support::{FakeAuth, TestApp, TestDb, TestResponse};

    use axum::http::StatusCode;

    use yuuka_core::{BotId, UserId, UserScope};

    use yuuka_web::test_support::{with_bot_query, TEST_BOT_ID};
    use yuuka_web::{AppState, WebConfig};

    use crate::dto::{NewPlaybook, NewSchedule};
    use crate::repo::PlaybookRepo;

    fn new_schedule(name: &str, cron: &str, enabled: bool) -> NewSchedule {
        NewSchedule {
            playbook_name: name.to_owned(),
            cron_expression: cron.to_owned(),
            description: String::new(),
            enabled,
        }
    }

    fn seed_db_with_path() -> (TestDb, std::path::PathBuf) {
        let db = TestDb::migrated();
        db.seed_users(&["u", "userA", "userB", "owner", "other", "intruder"]);
        let path = db.path().to_path_buf();
        (db, path)
    }

    fn seed_db() -> TestDb {
        seed_db_with_path().0
    }

    fn scope(user: &str) -> UserScope {
        UserScope::new(UserId::new(user), BotId::system_default())
    }

    fn new_playbook(name: &str, title: &str, keywords: Vec<String>) -> NewPlaybook {
        NewPlaybook {
            name: name.to_owned(),
            title: title.to_owned(),
            keywords,
            description: String::new(),
            steps: "step one".to_owned(),
        }
    }

    #[tokio::test]
    async fn save_list_and_scope_isolation() {
        let db = seed_db();
        let repo = PlaybookRepo::new(&db);
        repo.save(
            &scope("userA"),
            new_playbook("Morning Routine", "朝の準備", vec!["朝".to_owned()]),
        )
        .await
        .unwrap();

        let listed = repo.list(&scope("userA"), None).await.unwrap();
        assert_eq!(listed.len(), 1);
        // Node parity: name は正規化される（空白→_・小文字化）。
        assert_eq!(listed[0].name, "morning_routine");
        assert_eq!(listed[0].title, "朝の準備");
        assert_eq!(listed[0].keywords, vec!["朝".to_owned()]);
        assert_eq!(listed[0].steps, "step one");

        // 別ユーザーには見えない（分離キーを型で強制）。
        assert!(repo.list(&scope("userB"), None).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn save_is_upsert() {
        let db = seed_db();
        let repo = PlaybookRepo::new(&db);
        repo.save(&scope("u"), new_playbook("pb", "v1", vec![]))
            .await
            .unwrap();
        let updated = repo
            .save(
                &scope("u"),
                NewPlaybook {
                    name: "pb".to_owned(),
                    title: "v2".to_owned(),
                    keywords: vec!["k".to_owned()],
                    description: "d".to_owned(),
                    steps: "s2".to_owned(),
                },
            )
            .await
            .unwrap();
        assert_eq!(updated.title, "v2");
        // upsert なので重複せず1件。
        let listed = repo.list(&scope("u"), None).await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].steps, "s2");
    }

    #[tokio::test]
    async fn get_and_delete() {
        let db = seed_db();
        let repo = PlaybookRepo::new(&db);
        repo.save(&scope("u"), new_playbook("pb", "t", vec![]))
            .await
            .unwrap();

        let got = repo
            .get(&scope("u"), "pb".to_owned())
            .await
            .unwrap()
            .expect("found");
        assert_eq!(got.title, "t");

        assert!(repo.delete(&scope("u"), "pb".to_owned()).await.unwrap());
        assert!(repo.list(&scope("u"), None).await.unwrap().is_empty());
        // 二重削除は false。
        assert!(!repo.delete(&scope("u"), "pb".to_owned()).await.unwrap());
    }

    #[tokio::test]
    async fn list_query_filters() {
        let db = seed_db();
        let repo = PlaybookRepo::new(&db);
        repo.save(&scope("u"), new_playbook("alpha", "First", vec![]))
            .await
            .unwrap();
        repo.save(&scope("u"), new_playbook("beta", "Second", vec![]))
            .await
            .unwrap();

        let hits = repo
            .list(&scope("u"), Some("alpha".to_owned()))
            .await
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "alpha");
        // 空 query は全件（Node の falsy 扱いと一致）。
        assert_eq!(
            repo.list(&scope("u"), Some(String::new()))
                .await
                .unwrap()
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn delete_is_scope_isolated() {
        let db = seed_db();
        let repo = PlaybookRepo::new(&db);
        repo.save(&scope("userA"), new_playbook("shared", "t", vec![]))
            .await
            .unwrap();
        // 別ユーザーは同名を削除できない（クロススコープ削除を防ぐ）。
        assert!(!repo
            .delete(&scope("userB"), "shared".to_owned())
            .await
            .unwrap());
        assert_eq!(repo.list(&scope("userA"), None).await.unwrap().len(), 1);
    }

    // ── 定期実行スケジュール / 実行履歴 ──

    #[tokio::test]
    async fn upsert_schedule_requires_existing_playbook() {
        let db = seed_db();
        let repo = PlaybookRepo::new(&db);
        // playbook が無ければ None（Node の「マクロが見つかりません」経路）。
        assert!(repo
            .upsert_schedule(&scope("u"), new_schedule("ghost", "0 8 * * *", true))
            .await
            .unwrap()
            .is_none());

        repo.save(&scope("u"), new_playbook("daily", "Daily", vec![]))
            .await
            .unwrap();
        let saved = repo
            .upsert_schedule(&scope("u"), new_schedule("daily", "0 8 * * *", true))
            .await
            .unwrap()
            .expect("schedule saved");
        assert_eq!(saved.playbook_name, "daily");
        assert_eq!(saved.cron_expression, "0 8 * * *");
        assert!(saved.enabled);
        assert_eq!(saved.bot_id, "system_default");
    }

    #[tokio::test]
    async fn upsert_schedule_is_upsert_on_user_and_name() {
        let db = seed_db();
        let repo = PlaybookRepo::new(&db);
        repo.save(&scope("u"), new_playbook("daily", "Daily", vec![]))
            .await
            .unwrap();
        repo.upsert_schedule(&scope("u"), new_schedule("daily", "0 8 * * *", true))
            .await
            .unwrap()
            .unwrap();
        let updated = repo
            .upsert_schedule(&scope("u"), new_schedule("daily", "30 9 * * *", false))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.cron_expression, "30 9 * * *");
        assert!(!updated.enabled);
        // UNIQUE(user_id, playbook_name) なので 1 件のまま。
        assert_eq!(repo.list_schedules(&scope("u")).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn enabling_or_retiming_counts_from_now() {
        let db = seed_db();
        let repo = PlaybookRepo::new(&db);
        let user = scope("u");
        repo.save(&user, new_playbook("daily", "Daily", vec![]))
            .await
            .unwrap();
        let set_long_ago = "UPDATE playbook_schedules SET due_from = '2020-01-01 00:00:00'";
        let saved = repo
            .upsert_schedule(&user, new_schedule("daily", "0 8 * * *", true))
            .await
            .unwrap()
            .unwrap();

        // 時刻も有効・無効も変えない保存では、過ぎた予定を失わない。時刻を変えたら、変える前の予定を数えない。
        for (cron, counts_from_now) in [("0 8 * * *", false), ("30 9 * * *", true)] {
            db.exec(set_long_ago);
            repo.upsert_schedule(&user, new_schedule("daily", cron, true))
                .await
                .unwrap();
            assert_eq!(
                due_from(&repo).await.as_str() > "2026",
                counts_from_now,
                "{cron}"
            );
        }
        // 止めていた間の予定も数えない。
        repo.toggle_schedule(&user, saved.id, false).await.unwrap();
        db.exec(set_long_ago);
        repo.toggle_schedule(&user, saved.id, true).await.unwrap();
        assert!(due_from(&repo).await.as_str() > "2026");
    }

    async fn due_from(repo: &PlaybookRepo<'_>) -> String {
        let cross = yuuka_core::CrossUserAccess::for_scheduled_task();
        let mut schedules = repo.list_enabled_schedules(cross).await.unwrap();
        schedules.remove(0).due_from
    }

    #[tokio::test]
    async fn list_schedules_is_user_scoped() {
        let db = seed_db();
        let repo = PlaybookRepo::new(&db);
        repo.save(&scope("userA"), new_playbook("a", "A", vec![]))
            .await
            .unwrap();
        repo.upsert_schedule(&scope("userA"), new_schedule("a", "0 8 * * *", true))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(repo.list_schedules(&scope("userA")).await.unwrap().len(), 1);
        // 別ユーザーには見えない。
        assert!(repo
            .list_schedules(&scope("userB"))
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn toggle_and_delete_schedule_enforce_ownership() {
        let db = seed_db();
        let repo = PlaybookRepo::new(&db);
        repo.save(&scope("owner"), new_playbook("pb", "PB", vec![]))
            .await
            .unwrap();
        let saved = repo
            .upsert_schedule(&scope("owner"), new_schedule("pb", "0 8 * * *", true))
            .await
            .unwrap()
            .unwrap();
        let id = saved.id;

        // 他人は toggle できない。
        assert!(!repo
            .toggle_schedule(&scope("intruder"), id, false)
            .await
            .unwrap());
        // オーナーは toggle 可・enabled が反映される。
        assert!(repo
            .toggle_schedule(&scope("owner"), id, false)
            .await
            .unwrap());
        let after = repo.list_schedules(&scope("owner")).await.unwrap();
        assert!(!after[0].enabled);

        // 他人は delete できない。
        assert!(!repo.delete_schedule(&scope("intruder"), id).await.unwrap());
        assert_eq!(repo.list_schedules(&scope("owner")).await.unwrap().len(), 1);
        // オーナーは delete 可。二重削除は false。
        assert!(repo.delete_schedule(&scope("owner"), id).await.unwrap());
        assert!(!repo.delete_schedule(&scope("owner"), id).await.unwrap());
        assert!(repo
            .list_schedules(&scope("owner"))
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn list_runs_scoped_and_filtered() {
        let (db, path) = seed_db_with_path();
        // playbook_runs を直接シードする（実行エンジンは未移植のため）。
        {
            let conn = rusqlite::Connection::open(&path).expect("open");
            conn.execute_batch(
                "INSERT INTO playbook_schedules (id, user_id, bot_id, playbook_name, cron_expression) VALUES \
                   (1, 'u', 'system_default', 'pb', '0 9 * * *'), \
                   (2, 'u', 'system_default', 'other', '0 9 * * *');
                 INSERT INTO playbook_runs (schedule_id, user_id, bot_id, playbook_name, status, output, started_at) \
                   VALUES (1, 'u', 'system_default', 'pb', 'success', 'ok1', '2026-07-01 10:00:00');
                 INSERT INTO playbook_runs (schedule_id, user_id, bot_id, playbook_name, status, output, started_at) \
                   VALUES (1, 'u', 'system_default', 'pb', 'failed', 'err', '2026-07-02 10:00:00');
                 INSERT INTO playbook_runs (schedule_id, user_id, bot_id, playbook_name, status, output, started_at) \
                   VALUES (2, 'u', 'system_default', 'other', 'running', '', '2026-07-03 10:00:00');
                 INSERT INTO playbook_runs (schedule_id, user_id, bot_id, playbook_name, status, output, started_at) \
                   VALUES (1, 'other', 'system_default', 'pb', 'success', 'x', '2026-07-04 10:00:00');",
            )
            .expect("seed runs");
        }
        let repo = PlaybookRepo::new(&db);
        // user スコープの 3 件のみ・started_at 降順。
        let all = repo.list_runs(&scope("u"), None).await.unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].started_at, "2026-07-03 10:00:00");
        // schedule_id=1 に絞ると 2 件。
        let s1 = repo.list_runs(&scope("u"), Some(1)).await.unwrap();
        assert_eq!(s1.len(), 2);
        assert!(s1.iter().all(|r| r.schedule_id == 1));
    }

    async fn app() -> TestApp {
        let auth = FakeAuth::default().into_backend();
        let db = seed_db();
        yuuka_web::test_support::seed_bot(&db, TEST_BOT_ID, "u").await;
        let state = AppState::new(auth, WebConfig::default(), db.db());
        TestApp::from_router(with_bot_query(
            super::routes().with_state(state),
            TEST_BOT_ID,
        ))
        .keep_db(db)
    }

    #[tokio::test]
    async fn route_save_then_list() {
        let app = app().await;
        let save = app
            .post("/api/playbooks/save")
            .json(r#"{"name":"hello","title":"Hi","keywords":["home"],"steps":"do it"}"#)
            .await;
        assert_eq!(save.status, StatusCode::OK);

        let list = app.get("/api/playbooks").await;
        assert_eq!(list.status, StatusCode::OK);
        let j = list.json();
        assert_eq!(j["success"], serde_json::json!(true));
        assert_eq!(j["playbooks"][0]["name"], serde_json::json!("hello"));
        assert_eq!(j["playbooks"][0]["keywords"][0], serde_json::json!("home"));
        // 内部列は露出しない（構造的フェイルクローズ）。
        assert!(j["playbooks"][0]["user_id"].is_null());
        assert!(j["playbooks"][0]["bot_id"].is_null());
        assert!(j["playbooks"][0]["id"].is_null());
        assert!(j["playbooks"][0]["created_at"].is_null());
    }

    // ── 定期実行スケジュール / 実行履歴（route レベル） ──

    async fn post_json(app: &TestApp, uri: &str, body: &'static str) -> TestResponse {
        app.post(uri).json(body).await
    }

    async fn body_json(resp: TestResponse) -> serde_json::Value {
        resp.json()
    }

    #[tokio::test]
    async fn route_schedule_save_list_toggle_delete() {
        let app = app().await;
        // playbook を先に作らないと schedule save は 400（マクロが見つかりません）。
        let pb = post_json(
            &app,
            "/api/playbooks/save",
            r#"{"name":"daily","title":"Daily","steps":"go"}"#,
        )
        .await;
        assert_eq!(pb.status, StatusCode::OK);

        // schedules/save 成功 → 200 + {success, message, schedule}。
        let save = post_json(
            &app,
            "/api/playbooks/schedules/save",
            r#"{"playbook_name":"daily","cron_expression":"0 8 * * *"}"#,
        )
        .await;
        assert_eq!(save.status, StatusCode::OK);
        let sj = body_json(save).await;
        assert_eq!(sj["success"], serde_json::json!(true));
        assert_eq!(
            sj["message"],
            serde_json::json!("スケジュール「daily」を保存しました。")
        );
        assert_eq!(sj["schedule"]["playbook_name"], serde_json::json!("daily"));
        assert_eq!(sj["schedule"]["enabled"], serde_json::json!(true));
        // 内部所有者列 user_id は露出しない。
        assert!(sj["schedule"]["user_id"].is_null());
        let id = sj["schedule"]["id"].as_i64().expect("id");

        // schedules 一覧に 1 件。
        let list = app.get("/api/playbooks/schedules").await;
        assert_eq!(list.status, StatusCode::OK);
        let lj = body_json(list).await;
        assert_eq!(lj["schedules"].as_array().unwrap().len(), 1);

        // toggle（無効化）→ 200 + 無効化メッセージ。
        let toggle = post_json(
            &app,
            "/api/playbooks/schedules/toggle",
            // format! を避け固定 id=1（AUTOINCREMENT の最初の行）。
            r#"{"id":1,"enabled":false}"#,
        )
        .await;
        assert_eq!(id, 1);
        assert_eq!(toggle.status, StatusCode::OK);
        let tj = body_json(toggle).await;
        assert_eq!(
            tj["message"],
            serde_json::json!("スケジュールを無効化しました。")
        );

        // delete → 200 + 削除メッセージ。
        let del = post_json(&app, "/api/playbooks/schedules/delete", r#"{"id":1}"#).await;
        assert_eq!(del.status, StatusCode::OK);
        let dj = body_json(del).await;
        assert_eq!(
            dj["message"],
            serde_json::json!("スケジュールを削除しました。")
        );
    }

    #[tokio::test]
    async fn route_schedule_save_missing_fields_400() {
        let app = app().await;
        let resp = post_json(
            &app,
            "/api/playbooks/schedules/save",
            r#"{"playbook_name":"","cron_expression":""}"#,
        )
        .await;
        assert_eq!(resp.status, StatusCode::BAD_REQUEST);
        let j = body_json(resp).await;
        assert_eq!(j["success"], serde_json::json!(false));
        assert_eq!(
            j["message"],
            serde_json::json!("playbookNameとcronExpressionは必須です。")
        );
    }

    #[tokio::test]
    async fn route_schedule_save_unknown_playbook_400() {
        let app = app().await;
        let resp = post_json(
            &app,
            "/api/playbooks/schedules/save",
            r#"{"playbook_name":"ghost","cron_expression":"0 8 * * *"}"#,
        )
        .await;
        assert_eq!(resp.status, StatusCode::BAD_REQUEST);
        let j = body_json(resp).await;
        assert_eq!(
            j["message"],
            serde_json::json!("マクロ「ghost」が見つかりません。")
        );
    }

    #[tokio::test]
    async fn route_schedule_save_invalid_cron_400() {
        // 5 フィールドでも実行時 parser が解釈できない式は保存させない（playbook 不在より先に判定）。
        let app = app().await;
        let resp = post_json(
            &app,
            "/api/playbooks/schedules/save",
            r#"{"playbook_name":"ghost","cron_expression":"99 99 * * *"}"#,
        )
        .await;
        assert_eq!(resp.status, StatusCode::BAD_REQUEST);
        let j = body_json(resp).await;
        assert_eq!(j["message"], serde_json::json!("無効なcron式です。"));
    }

    #[tokio::test]
    async fn route_toggle_missing_id_400() {
        let app = app().await;
        let resp = post_json(
            &app,
            "/api/playbooks/schedules/toggle",
            r#"{"enabled":true}"#,
        )
        .await;
        assert_eq!(resp.status, StatusCode::BAD_REQUEST);
        let j = body_json(resp).await;
        assert_eq!(j["message"], serde_json::json!("idは必須です。"));
    }

    #[tokio::test]
    async fn route_delete_missing_id_400() {
        let app = app().await;
        let resp = post_json(&app, "/api/playbooks/schedules/delete", r#"{}"#).await;
        assert_eq!(resp.status, StatusCode::BAD_REQUEST);
        let j = body_json(resp).await;
        assert_eq!(j["message"], serde_json::json!("idは必須です。"));
    }

    #[tokio::test]
    async fn route_toggle_unknown_id_400() {
        let app = app().await;
        let resp = post_json(
            &app,
            "/api/playbooks/schedules/toggle",
            r#"{"id":999,"enabled":true}"#,
        )
        .await;
        assert_eq!(resp.status, StatusCode::BAD_REQUEST);
        let j = body_json(resp).await;
        assert_eq!(
            j["message"],
            serde_json::json!("スケジュールが見つかりません。")
        );
    }

    #[tokio::test]
    async fn route_runs_empty_ok() {
        let app = app().await;
        let resp = app.get("/api/playbooks/runs").await;
        assert_eq!(resp.status, StatusCode::OK);
        let j = body_json(resp).await;
        assert_eq!(j["success"], serde_json::json!(true));
        assert_eq!(j["runs"].as_array().unwrap().len(), 0);
    }

    /// 件数は新規だけ、最短間隔は新規か式を変えるときだけ見る（既存の行の編集は止めない）。
    #[tokio::test]
    async fn schedule_limits_apply_to_new_rows_and_changed_exprs() {
        let db = seed_db();
        let repo = PlaybookRepo::new(&db);
        for name in ["a", "b"] {
            repo.save(&scope("u"), new_playbook(name, name, vec![]))
                .await
                .unwrap();
        }
        // 上限を設定する前からある、毎分のスケジュール。
        repo.upsert_schedule(&scope("u"), new_schedule("a", "* * * * *", true))
            .await
            .unwrap()
            .unwrap();

        let db = db.with_limits(yuuka_core::Limits {
            playbook_schedules: Some(1),
            schedule_min_interval_minutes: 10,
            ..Default::default()
        });
        let repo = PlaybookRepo::new(&db);
        let refused = |r| matches!(r, Err(yuuka_core::DbError::LimitReached(_)));

        // 式を変えない編集（無効化）は通る。
        let kept = repo
            .upsert_schedule(&scope("u"), new_schedule("a", "* * * * *", false))
            .await
            .unwrap()
            .unwrap();
        assert!(!kept.enabled);
        // 短い式への変更と、2 件目は断る。
        assert!(refused(
            repo.upsert_schedule(&scope("u"), new_schedule("a", "*/5 * * * *", true))
                .await
        ));
        assert!(refused(
            repo.upsert_schedule(&scope("u"), new_schedule("b", "0 9 * * *", true))
                .await
        ));
        // 十分に長い式へは変えられる。
        assert!(repo
            .upsert_schedule(&scope("u"), new_schedule("a", "*/10 * * * *", true))
            .await
            .unwrap()
            .is_some());
    }
}
