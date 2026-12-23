//! Web Push の保存（`web_push_vapid`・`web_push_subscriptions`・`users.web_push_*`）。

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use rusqlite::params;
use yuuka_core::DbError;
use yuuka_crypto::SystemCrypto;
use yuuka_db::{map_sqlite, query_all, query_opt};
use yuuka_web::Db;

use super::crypto::VapidKey;

/// 1 人が登録できる端末の数。超えたら古いものから外す。
const MAX_SUBSCRIPTIONS: u32 = 20;

/// 利用者へ送るか。設定していなければ、Discord 未連携はオン・連携済みはオフ（二重に届くのを防ぐ）。
const ENABLED_SQL: &str = "COALESCE(u.web_push_enabled, u.discord_id IS NULL)";

/// 保存してある VAPID 鍵を読む。無ければ作って、システム鍵で暗号化して保存する。
///
/// # Errors
/// DB の失敗・鍵を復号できないとき（作り直すと登録済みの端末へ送れなくなるので、自動では作り直さない）。
pub(super) async fn load_or_create_vapid(
    db: &Db,
    crypto: &SystemCrypto,
) -> Result<VapidKey, String> {
    let saved: Option<(String, String, String)> = db
        .read
        .read(|conn| {
            query_opt(
                conn,
                "SELECT private_key_encrypted, private_key_iv, private_key_tag \
                 FROM web_push_vapid WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
        })
        .await
        .map_err(|e| format!("VAPID の鍵を読めません: {e}"))?;
    if let Some((encrypted, iv, tag)) = saved {
        let encoded = crypto
            .decrypt_text(&encrypted, &iv, &tag)
            .map_err(|e| format!("VAPID の鍵を復号できません: {e}"))?;
        let der = STANDARD
            .decode(encoded)
            .map_err(|_| "VAPID の鍵の形式が違います".to_owned())?;
        return VapidKey::from_pkcs8(&der);
    }
    let der = VapidKey::generate_pkcs8()?;
    let key = VapidKey::from_pkcs8(&der)?;
    let sealed = crypto
        .encrypt_text(&STANDARD.encode(&der))
        .map_err(|e| format!("VAPID の鍵を暗号化できません: {e}"))?;
    db.writer
        .execute(move |conn| {
            conn.execute(
                "INSERT INTO web_push_vapid \
                   (id, private_key_encrypted, private_key_iv, private_key_tag) \
                 VALUES (1, ?1, ?2, ?3)",
                params![sealed.encrypted, sealed.iv, sealed.auth_tag],
            )
            .map_err(map_sqlite)
        })
        .await
        .map_err(|e| format!("VAPID の鍵を保存できません: {e}"))?;
    Ok(key)
}

/// 利用者の設定と、登録済みの端末。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UserPush {
    /// 送るか（既定を反映した値）。
    pub enabled: bool,
    /// 通知に内容を載せないか。
    pub hide_content: bool,
    pub discord_linked: bool,
    pub endpoints: Vec<String>,
}

/// 利用者の設定と端末を読む（利用者がいなければ `None`）。
///
/// # Errors
/// DB 失敗時 [`DbError`]。
pub(super) async fn user_push(db: &Db, user_id: &str) -> Result<Option<UserPush>, DbError> {
    let uid = user_id.to_owned();
    db.read
        .read(move |conn| {
            let settings: Option<(bool, bool, bool)> = query_opt(
                conn,
                &format!(
                    "SELECT {ENABLED_SQL}, u.web_push_hide_content, u.discord_id IS NOT NULL \
                     FROM users u WHERE u.id = ?1"
                ),
                params![uid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            let Some((enabled, hide_content, discord_linked)) = settings else {
                return Ok(None);
            };
            let endpoints = query_all(
                conn,
                "SELECT endpoint FROM web_push_subscriptions WHERE user_id = ?1 ORDER BY id",
                params![uid],
                |r| r.get(0),
            )?;
            Ok(Some(UserPush {
                enabled,
                hide_content,
                discord_linked,
                endpoints,
            }))
        })
        .await
}

/// 設定を変える（`None` の項目は変えない）。
///
/// # Errors
/// DB 失敗時 [`DbError`]。
pub(super) async fn update_settings(
    db: &Db,
    user_id: &str,
    enabled: Option<bool>,
    hide_content: Option<bool>,
) -> Result<(), DbError> {
    let uid = user_id.to_owned();
    db.writer
        .execute(move |conn| {
            conn.execute(
                "UPDATE users SET web_push_enabled = COALESCE(?2, web_push_enabled), \
                   web_push_hide_content = COALESCE(?3, web_push_hide_content), \
                   updated_at = datetime('now', 'localtime') \
                 WHERE id = ?1",
                params![uid, enabled, hide_content],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// 端末を登録する。同じ宛先が（別の利用者のものでも）あれば、この利用者の登録に置き換える。
///
/// # Errors
/// DB 失敗時 [`DbError`]。
pub(super) async fn subscribe(
    db: &Db,
    user_id: &str,
    endpoint: &str,
    p256dh: &str,
    auth: &str,
) -> Result<(), DbError> {
    let (uid, endpoint, p256dh, auth) = (
        user_id.to_owned(),
        endpoint.to_owned(),
        p256dh.to_owned(),
        auth.to_owned(),
    );
    db.writer
        .transaction(move |tx| {
            // 入れ直して id を新しくする（上限を超えたときに、登録し直した端末が古い扱いにならないように）。
            tx.execute(
                "DELETE FROM web_push_subscriptions WHERE endpoint = ?1",
                params![endpoint],
            )
            .map_err(map_sqlite)?;
            tx.execute(
                "INSERT INTO web_push_subscriptions (user_id, endpoint, p256dh, auth) \
                 VALUES (?1, ?2, ?3, ?4)",
                params![uid, endpoint, p256dh, auth],
            )
            .map_err(map_sqlite)?;
            tx.execute(
                "DELETE FROM web_push_subscriptions WHERE user_id = ?1 AND id NOT IN \
                   (SELECT id FROM web_push_subscriptions WHERE user_id = ?1 \
                    ORDER BY id DESC LIMIT ?2)",
                params![uid, MAX_SUBSCRIPTIONS],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// 利用者の端末の登録を外す（`endpoint` が `None` ならすべて）。外した数を返す。
///
/// # Errors
/// DB 失敗時 [`DbError`]。
pub(super) async fn unsubscribe(
    db: &Db,
    user_id: &str,
    endpoint: Option<&str>,
) -> Result<usize, DbError> {
    let (uid, endpoint) = (user_id.to_owned(), endpoint.map(str::to_owned));
    db.writer
        .execute(move |conn| {
            conn.execute(
                "DELETE FROM web_push_subscriptions \
                 WHERE user_id = ?1 AND (?2 IS NULL OR endpoint = ?2)",
                params![uid, endpoint],
            )
            .map_err(map_sqlite)
        })
        .await
}

/// 送信先の端末。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Target {
    pub id: i64,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
    pub hide_content: bool,
}

/// 利用者へ送る端末（送らない設定なら空）。
///
/// # Errors
/// DB 失敗時 [`DbError`]。
pub(super) async fn targets(db: &Db, user_id: &str) -> Result<Vec<Target>, DbError> {
    let uid = user_id.to_owned();
    db.read
        .read(move |conn| {
            query_all(
                conn,
                &format!(
                    "SELECT s.id, s.endpoint, s.p256dh, s.auth, u.web_push_hide_content \
                     FROM web_push_subscriptions s JOIN users u ON u.id = s.user_id \
                     WHERE s.user_id = ?1 AND {ENABLED_SQL} ORDER BY s.id"
                ),
                params![uid],
                |r| {
                    Ok(Target {
                        id: r.get(0)?,
                        endpoint: r.get(1)?,
                        p256dh: r.get(2)?,
                        auth: r.get(3)?,
                        hide_content: r.get(4)?,
                    })
                },
            )
        })
        .await
}

/// 失効した購読を消す。
///
/// # Errors
/// DB 失敗時 [`DbError`]。
pub(super) async fn remove_expired(db: &Db, id: i64) -> Result<(), DbError> {
    db.writer
        .execute(move |conn| {
            conn.execute(
                "DELETE FROM web_push_subscriptions WHERE id = ?1",
                params![id],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use yuuka_test_support::TestDb;

    async fn endpoints(db: &Db, user: &str) -> Vec<String> {
        user_push(db, user).await.unwrap().unwrap().endpoints
    }

    #[tokio::test]
    async fn vapid_key_is_created_once_and_reused() {
        let db = TestDb::migrated();
        let crypto = SystemCrypto::new("test-secret".into()).unwrap();
        let first = load_or_create_vapid(&db, &crypto).await.unwrap();
        let second = load_or_create_vapid(&db, &crypto).await.unwrap();
        assert_eq!(first.public_key(), second.public_key());
        // 別のシークレットでは復号できない。鍵は作り直さない。
        let other = SystemCrypto::new("other-secret".into()).unwrap();
        assert!(load_or_create_vapid(&db, &other).await.is_err());
        let third = load_or_create_vapid(&db, &crypto).await.unwrap();
        assert_eq!(first.public_key(), third.public_key());
    }

    /// 既定は Discord 未連携だけオン。設定した値は連携の有無より優先する。
    #[tokio::test]
    async fn linked_users_are_off_until_they_opt_in() {
        let db = TestDb::migrated();
        db.seed_users(&["web", "linked"]);
        db.exec("UPDATE users SET discord_id = '111' WHERE id = 'linked'");
        for user in ["web", "linked"] {
            subscribe(&db, user, &format!("https://push.example/{user}"), "k", "a")
                .await
                .unwrap();
        }
        assert_eq!(targets(&db, "web").await.unwrap().len(), 1);
        assert!(targets(&db, "linked").await.unwrap().is_empty());
        let state = user_push(&db, "linked").await.unwrap().unwrap();
        assert!(state.discord_linked && !state.enabled && !state.hide_content);

        update_settings(&db, "linked", Some(true), Some(true))
            .await
            .unwrap();
        let sent = targets(&db, "linked").await.unwrap();
        assert!(sent.iter().all(|t| t.hide_content) && sent.len() == 1);
        // 片方だけ変えても、もう片方は残る。
        update_settings(&db, "linked", None, Some(false))
            .await
            .unwrap();
        let state = user_push(&db, "linked").await.unwrap().unwrap();
        assert!(state.enabled && !state.hide_content);

        update_settings(&db, "web", Some(false), None)
            .await
            .unwrap();
        assert!(targets(&db, "web").await.unwrap().is_empty());
        assert!(user_push(&db, "nobody").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn an_endpoint_belongs_to_the_last_user_who_registered_it() {
        let db = TestDb::migrated();
        db.seed_users(&["a", "b"]);
        subscribe(&db, "a", "https://push.example/1", "k", "a")
            .await
            .unwrap();
        subscribe(&db, "b", "https://push.example/1", "k2", "a2")
            .await
            .unwrap();
        assert!(endpoints(&db, "a").await.is_empty());
        assert_eq!(endpoints(&db, "b").await, ["https://push.example/1"]);

        // 他人の登録は外せない。
        let removed = unsubscribe(&db, "a", Some("https://push.example/1"))
            .await
            .unwrap();
        assert_eq!(removed, 0);
        subscribe(&db, "b", "https://push.example/2", "k", "a")
            .await
            .unwrap();
        assert_eq!(unsubscribe(&db, "b", None).await.unwrap(), 2);
    }

    #[tokio::test]
    async fn old_devices_are_dropped_over_the_limit() {
        let db = TestDb::migrated();
        db.seed_users(&["u"]);
        for i in 0..=MAX_SUBSCRIPTIONS {
            subscribe(&db, "u", &format!("https://push.example/{i}"), "k", "a")
                .await
                .unwrap();
        }
        let left = endpoints(&db, "u").await;
        assert_eq!(left.len(), 20);
        assert_eq!(
            left.first().map(String::as_str),
            Some("https://push.example/1")
        );
    }

    #[tokio::test]
    async fn expired_subscriptions_and_deleted_users_leave_nothing() {
        let db = TestDb::migrated();
        db.seed_users(&["u"]);
        for i in 0..2 {
            subscribe(&db, "u", &format!("https://push.example/{i}"), "k", "a")
                .await
                .unwrap();
        }
        let id = targets(&db, "u").await.unwrap().first().unwrap().id;
        remove_expired(&db, id).await.unwrap();
        assert_eq!(endpoints(&db, "u").await, ["https://push.example/1"]);

        db.writer
            .execute(|conn| {
                conn.execute("DELETE FROM users WHERE id = 'u'", [])
                    .map_err(map_sqlite)
            })
            .await
            .unwrap();
        let left: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM web_push_subscriptions", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(left, 0);
    }
}
