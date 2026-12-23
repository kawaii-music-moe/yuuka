//! `users` テーブルの認証向け CRUD（Node `src/db/userRepo.ts` パリティ）。
//!
//! 本人認証は OIDC プロバイダー（標準は sk-account）だけが担い、Yuuka は認証情報（パスワード等）を一切持たない。
//! `users.salt` は Argon2id ユーザー鍵導出用の **16 バイト CSPRNG hex**
//! （[`yuuka_crypto::generate_user_salt`]）を生成時に一度だけ設定し、以後変更しない。

use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::params;
use yuuka_core::{DbError, RegistrationMode};
use yuuka_crypto::generate_user_salt;
use yuuka_db::{execute_changed, map_sqlite, query_all, query_opt};
use yuuka_types::Role;
use yuuka_web::Db;

/// 認証に必要な最小のユーザー行。
#[derive(Debug, Clone)]
pub struct AuthUser {
    /// Discord ID（PK）。
    pub discord_id: String,
    /// 表示名。
    pub username: String,
    /// 権限ロール（生文字列 `'user'`/`'admin'`）。
    pub role: String,
}

/// `users.role`（`'user'`/`'admin'`）を [`Role`] へ（未知は `User`）。
#[must_use]
pub fn role_from_str(raw: &str) -> Role {
    Role::from_db(raw)
}

/// [`Role`] を `users.role` 文字列へ（新規作成の INSERT 用）。
fn role_text(role: Role) -> &'static str {
    match role {
        Role::Admin => "admin",
        Role::User => "user",
    }
}

/// Discord ID でユーザーを引く（Node `getUserByDiscordId`）。不在は `Ok(None)`。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn get_user_by_discord_id(
    db: &Db,
    discord_id: &str,
) -> Result<Option<AuthUser>, DbError> {
    let id = discord_id.to_owned();
    db.read
        .read(move |conn| {
            query_opt(
                conn,
                "SELECT id, username, role FROM users WHERE id = ?1",
                params![id],
                |r| {
                    Ok(AuthUser {
                        discord_id: r.get(0)?,
                        username: r.get(1)?,
                        role: r.get(2)?,
                    })
                },
            )
        })
        .await
}

/// ユーザーが Admin ロールか（Node `isAdmin`）。行が無ければ `false`。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn is_admin(db: &Db, discord_id: &str) -> Result<bool, DbError> {
    let id = discord_id.to_owned();
    db.read
        .read(move |conn| {
            let role: Option<String> = query_opt(
                conn,
                "SELECT role FROM users WHERE id = ?1",
                params![id],
                |r| r.get::<_, String>(0),
            )?;
            Ok(role.as_deref() == Some("admin"))
        })
        .await
}

/// 外部キーで `users` に連鎖しない表のうち、本人の行（`user_id`）を消すもの。
/// 会話の添付（`message_attachments`）と全文検索の索引は、`message_logs` の削除に連鎖する。
/// 操作の記録（`audit_logs`）は、誰がいつ消したかを追えるように残す。
const DELETE_BY_USER: [&str; 6] = [
    "DELETE FROM message_logs WHERE user_id = ?1",
    "DELETE FROM synapses WHERE user_id = ?1",
    "DELETE FROM tool_outcomes WHERE user_id = ?1",
    "DELETE FROM topic_tool_stats WHERE user_id = ?1",
    "DELETE FROM day_plan_blocks WHERE user_id = ?1",
    "DELETE FROM timeline_records WHERE user_id = ?1",
];

/// 本人の Bot に紐づく会話と、会話から作ったもの。ほかの人の発言も含めて消す（Bot も一緒に消えるため）。
const DELETE_BY_OWNED_BOT: [&str; 4] = [
    "DELETE FROM message_logs WHERE bot_id IN (SELECT id FROM bots WHERE user_id = ?1)",
    "DELETE FROM synapses WHERE bot_id IN (SELECT id FROM bots WHERE user_id = ?1)",
    "DELETE FROM tool_outcomes WHERE bot_id IN (SELECT id FROM bots WHERE user_id = ?1)",
    "DELETE FROM topic_tool_stats WHERE bot_id IN (SELECT id FROM bots WHERE user_id = ?1)",
];

/// ユーザーと、そのデータを削除する。削除できれば `true`。
///
/// 多くの表は FK ON DELETE CASCADE で消える。連鎖しない会話ログ・会話の記憶などは、本人の分と、
/// 本人が持つ Bot に紐づく分をここで消す。管理画面のユーザー削除と本人のアカウント削除で共用する。
///
/// # Errors
/// 書き込み・写真などのファイルの削除に失敗したとき [`DbError`]（何も消さずに戻す）。
pub async fn delete_user(db: &Db, user_id: &str) -> Result<bool, DbError> {
    delete_user_with_media_dir(db, user_id, PathBuf::from("data/media")).await
}

async fn delete_user_with_media_dir(
    db: &Db,
    user_id: &str,
    media_dir: PathBuf,
) -> Result<bool, DbError> {
    let user_id = user_id.to_owned();
    db.writer
        .transaction(move |tx| {
            let Some(discord_id) = query_opt(
                tx,
                "SELECT discord_id FROM users WHERE id = ?1",
                params![user_id],
                |r| r.get::<_, Option<String>>(0),
            )?
            else {
                return Ok(false);
            };
            let media: Vec<String> = query_all(
                tx,
                "SELECT DISTINCT media_path FROM timeline_records \
                 WHERE user_id = ?1 AND media_path IS NOT NULL",
                params![user_id],
                |r| r.get(0),
            )?;
            for id in speaker_ids(tx, &user_id, discord_id)? {
                for sql in DELETE_BY_USER {
                    tx.execute(sql, params![id]).map_err(map_sqlite)?;
                }
            }
            for sql in DELETE_BY_OWNED_BOT {
                tx.execute(sql, params![user_id]).map_err(map_sqlite)?;
            }
            let deleted = execute_changed(tx, "DELETE FROM users WHERE id = ?1", params![user_id])?;
            for name in media {
                let used: bool = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM timeline_records WHERE media_path = ?1)",
                        params![name],
                        |r| r.get(0),
                    )
                    .map_err(map_sqlite)?;
                if !used {
                    remove_media(&media_dir, &name)?;
                }
            }
            Ok(deleted)
        })
        .await
}

/// 本人の行に付いている `user_id`。Discord を連携する前にサーバーで話した分は Discord ID
/// （同じ ID の利用者が別に居たときは `discord:<ID>`）で残っているので、それも含める。
fn speaker_ids(
    conn: &rusqlite::Connection,
    user_id: &str,
    discord_id: Option<String>,
) -> Result<Vec<String>, DbError> {
    let mut ids = vec![user_id.to_owned()];
    if let Some(discord_id) = discord_id {
        ids.push(format!("discord:{discord_id}"));
        // 別の利用者の ID と同じなら、その利用者のデータなので消さない。
        let other_user: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1)",
                params![discord_id],
                |r| r.get(0),
            )
            .map_err(map_sqlite)?;
        if !other_user {
            ids.push(discord_id);
        }
    }
    Ok(ids)
}

/// 旧形式の写真・動画のファイルを消す。保存先の直下のファイル名だけを受け付け、無ければ何もしない。
fn remove_media(media_dir: &Path, name: &str) -> Result<(), DbError> {
    let mut parts = Path::new(name).components();
    if !matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    ) {
        return Ok(());
    }
    match std::fs::remove_file(media_dir.join(name)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(DbError::Operation(format!("メディアの削除: {e}")))
        }
        _ => Ok(()),
    }
}

/// `system_default` を除く、指定オーナーの Bot ID 一覧（ユーザー削除時の Bot 停止ループ用）。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn bot_ids_owned_by(db: &Db, user_id: &str) -> Result<Vec<String>, DbError> {
    let user_id = user_id.to_owned();
    db.read
        .read(move |conn| {
            query_all(
                conn,
                "SELECT id FROM bots WHERE user_id = ?1 AND id != 'system_default'",
                params![user_id],
                |row| row.get::<_, String>(0),
            )
        })
        .await
}

/// OIDC の `sub`（`users.sk_account_id`）から利用者 ID（`users.id`）を引く。不在は `Ok(None)`。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn user_id_by_subject(db: &Db, sk_account_id: &str) -> Result<Option<String>, DbError> {
    let id = sk_account_id.to_owned();
    db.read
        .read(move |conn| {
            query_opt(
                conn,
                "SELECT id FROM users WHERE sk_account_id = ?1",
                params![id],
                |r| r.get(0),
            )
        })
        .await
}

/// ログイン時に初期 admin を決める指定と、新規登録の扱い。
///
/// 管理者は `ADMIN_DISCORD_IDS`（Discord ID）・`ADMIN_OIDC_SUBJECTS`（OIDC の `sub`）・`ADMIN_EMAILS`
/// （確認済みのメール）のどれかで明示した人だけにする。既存利用者のロールはログインで変えない
/// （docs/design/optional_discord.md §4.2）。
#[derive(Debug, Clone, Default)]
pub struct LoginPolicy {
    /// `ADMIN_DISCORD_IDS`。
    pub admin_discord_ids: Vec<String>,
    /// `ADMIN_OIDC_SUBJECTS`。
    pub admin_subjects: Vec<String>,
    /// `ADMIN_EMAILS`（大文字小文字は区別しない）。
    pub admin_emails: Vec<String>,
    /// `REGISTRATION_MODE`。
    pub registration: RegistrationMode,
}

impl LoginPolicy {
    /// 初期 admin の指定が 1 つでもあるか。
    #[must_use]
    pub fn has_admin(&self) -> bool {
        !(self.admin_discord_ids.is_empty()
            && self.admin_subjects.is_empty()
            && self.admin_emails.is_empty())
    }

    fn is_admin(&self, identity: &LoginIdentity) -> bool {
        self.admin_subjects.iter().any(|s| s == &identity.subject)
            || identity
                .discord_id
                .as_ref()
                .is_some_and(|d| self.admin_discord_ids.iter().any(|a| a == d))
            || identity
                .email
                .as_ref()
                .is_some_and(|e| self.admin_emails.iter().any(|a| a.eq_ignore_ascii_case(e)))
    }
}

/// OIDC プロバイダーが確かめた本人の情報。
#[derive(Debug, Clone)]
pub struct LoginIdentity {
    /// OIDC の `sub`（`users.sk_account_id`）。
    pub subject: String,
    /// Discord ID（ID トークンの claim にあれば）。
    pub discord_id: Option<String>,
    /// 確認済みのメールアドレス。
    pub email: Option<String>,
    /// 表示名。
    pub username: String,
}

/// ログインで確定した利用者。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginUser {
    /// 利用者 ID（`users.id`）。
    pub user_id: String,
    /// ロール。
    pub role: Role,
}

/// ログインを断る理由（利用者へそのまま見せる文言を持つ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginRejection {
    /// Discord アカウントや OIDC アカウントが、別の利用者に連携済み。統合はしない（§9）。
    Conflict(&'static str),
    /// `REGISTRATION_MODE=closed` で、初めてログインした人。
    RegistrationClosed,
    /// `REGISTRATION_MODE=invite` で、招待コードを持たずに初めてログインした人。
    InviteRequired,
    /// 招待コードが見つからない・使用済み・期限切れ。
    InviteInvalid,
}

impl LoginRejection {
    /// 利用者へ見せる文言。
    #[must_use]
    pub fn message(&self) -> &'static str {
        match self {
            Self::Conflict(message) => message,
            Self::RegistrationClosed => {
                "新規登録は受け付けていません。管理者に問い合わせてください。"
            }
            Self::InviteRequired => {
                "新規登録には招待コードが必要です。管理者から届いた招待リンクを開いてログインしてください。"
            }
            Self::InviteInvalid => {
                "招待コードが無効か、使用済み・期限切れです。管理者に新しい招待を依頼してください。"
            }
        }
    }
}

const DISCORD_TAKEN: &str =
    "この Discord アカウントは別のユーザーに連携されています。管理者に問い合わせてください。";
const DISCORD_MISMATCH: &str =
    "このアカウントは別の Discord アカウントに連携されています。管理者に問い合わせてください。";

/// OIDC プロバイダーが確定した利用者（`sub`）を Yuuka の利用者へ結び付ける（§4.1）。
///
/// 1. `sub`（列名は sk-account 時代のまま `sk_account_id`）で利用者を引く。claim に Discord ID が
///    あり、まだ連携していなければ連携する。
/// 2. 見つからなければ、claim の Discord ID で、まだ `sub` に結び付いていない利用者（旧環境から移した
///    行など）を一度だけ引き受ける。
/// 3. それでも無ければ、`REGISTRATION_MODE` が許すときだけ新しく作る（`invite` は招待コードが要る。
///    `ADMIN_*` で明示した管理者は、どの方式でも登録できる）。利用者 ID は、Discord ID が
///    あればそれと同じ値、無ければ UUIDv7。Bot のメンバー一覧など Discord ID で持つ表と食い違わない
///    よう、ログイン時点で Discord ID が分かる利用者は `id = discord_id` にそろえる。
///
/// Discord アカウントの衝突は統合せずに断る。表示名は毎回プロバイダーの値で更新する。
///
/// # Errors
/// salt・ID の生成失敗、DB 失敗時 [`DbError`]。断るときは `Ok(Err(LoginRejection))`。
pub async fn upsert_from_oidc(
    db: &Db,
    identity: &LoginIdentity,
    policy: &LoginPolicy,
    invite: Option<&str>,
) -> Result<Result<LoginUser, LoginRejection>, DbError> {
    let salt = generate_user_salt().map_err(|e| DbError::Operation(format!("salt 生成: {e}")))?;
    let new_id = new_user_id()?;
    let is_admin = policy.is_admin(identity);
    let registration = policy.registration;
    let identity = identity.clone();
    let invite = invite.map(str::to_owned);
    db.writer
        .transaction(move |tx| {
            let LoginIdentity {
                subject,
                discord_id,
                username,
                ..
            } = identity;

            // 1) sub で引く。
            let linked: Option<(String, String, Option<String>)> = query_opt(
                tx,
                "SELECT id, role, discord_id FROM users WHERE sk_account_id = ?1",
                params![subject],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            if let Some((user_id, role, linked_discord)) = linked {
                match (linked_discord.as_deref(), discord_id.as_deref()) {
                    (Some(have), Some(claim)) if have != claim => {
                        return Ok(Err(LoginRejection::Conflict(DISCORD_MISMATCH)));
                    }
                    (None, Some(claim)) => {
                        let taken: bool = tx
                            .query_row(
                                "SELECT EXISTS(SELECT 1 FROM users WHERE discord_id = ?1 AND id != ?2)",
                                params![claim, user_id],
                                |r| r.get(0),
                            )
                            .map_err(map_sqlite)?;
                        if taken {
                            return Ok(Err(LoginRejection::Conflict(DISCORD_TAKEN)));
                        }
                        tx.execute(
                            "UPDATE users SET discord_id = ?1, discord_linked_at = datetime('now','localtime') \
                             WHERE id = ?2",
                            params![claim, user_id],
                        )
                        .map_err(map_sqlite)?;
                    }
                    _ => {}
                }
                tx.execute(
                    "UPDATE users SET username = ?1, updated_at = datetime('now','localtime') WHERE id = ?2",
                    params![username, user_id],
                )
                .map_err(map_sqlite)?;
                return Ok(Ok(LoginUser {
                    user_id,
                    role: role_from_str(&role),
                }));
            }

            // 2) claim の Discord ID で、sub に未紐付けの利用者を引き受ける。
            if let Some(claim) = discord_id.as_deref() {
                let existing: Option<(String, String, Option<String>)> = query_opt(
                    tx,
                    "SELECT id, role, sk_account_id FROM users WHERE discord_id = ?1",
                    params![claim],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?;
                if let Some((user_id, role, other_link)) = existing {
                    // 同じ Discord ID が別の OIDC アカウントへ結び付いていれば、乗っ取りとして断る。
                    if other_link.is_some_and(|other| other != subject) {
                        return Ok(Err(LoginRejection::Conflict(DISCORD_TAKEN)));
                    }
                    tx.execute(
                        "UPDATE users SET sk_account_id = ?1, username = ?2, updated_at = datetime('now','localtime') \
                         WHERE id = ?3",
                        params![subject, username, user_id],
                    )
                    .map_err(map_sqlite)?;
                    return Ok(Ok(LoginUser {
                        user_id,
                        role: role_from_str(&role),
                    }));
                }
            }

            // 3) 新規登録。招待制なら、利用者の作成と同じトランザクションでコードを予約する。
            // ADMIN_* で明示した管理者は、招待コードを発行する人がまだいない初回でも入れるよう、どの方式でも登録できる。
            let reserved = match registration {
                _ if is_admin => None,
                RegistrationMode::Closed => return Ok(Err(LoginRejection::RegistrationClosed)),
                RegistrationMode::Open => None,
                RegistrationMode::Invite => {
                    let Some(code) = invite else {
                        return Ok(Err(LoginRejection::InviteRequired));
                    };
                    if !crate::invite::reserve(tx, &code)? {
                        return Ok(Err(LoginRejection::InviteInvalid));
                    }
                    Some(code)
                }
            };
            let role = if is_admin { Role::Admin } else { Role::User };
            // Discord ID をそのまま利用者 ID にする。ただし、Discord 連携を解除した旧来の利用者（id = 旧 Discord ID）が
            // その値を使っていれば、重複しないよう UUIDv7 にする（連携は新しい利用者に付く）。
            let user_id = match discord_id.as_deref() {
                Some(claim) => {
                    let id_in_use: bool = tx
                        .query_row(
                            "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1)",
                            params![claim],
                            |r| r.get(0),
                        )
                        .map_err(map_sqlite)?;
                    if id_in_use {
                        new_id
                    } else {
                        claim.to_owned()
                    }
                }
                None => new_id,
            };
            tx.execute(
                // Discord 未連携の利用者は、通知を Web の受信箱へ届ける（§6.1）。
                "INSERT INTO users (id, discord_id, discord_linked_at, notify_target_type, username, salt, role, sk_account_id) \
                 VALUES (?1, ?2, CASE WHEN ?2 IS NULL THEN NULL ELSE datetime('now','localtime') END, \
                         CASE WHEN ?2 IS NULL THEN 'web' ELSE 'dm' END, ?3, ?4, ?5, ?6)",
                params![user_id, discord_id, username, salt, role_text(role), subject],
            )
            .map_err(map_sqlite)?;
            if let Some(code) = reserved {
                crate::invite::mark_used(tx, &code, &user_id)?;
            }
            Ok(Ok(LoginUser { user_id, role }))
        })
        .await
}

/// 連携中の Discord アカウント（画面表示用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscordLink {
    pub discord_id: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
}

/// 利用者の Discord 連携の状態（`users.discord_id` と表示名・アイコン）。利用者がいなければ `Ok(None)`、
/// 未連携なら `Ok(Some(None))`。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn discord_link_of(
    db: &Db,
    user_id: &str,
) -> Result<Option<Option<DiscordLink>>, DbError> {
    let id = user_id.to_owned();
    db.read
        .read(move |conn| {
            query_opt(
                conn,
                "SELECT discord_id, discord_display_name, discord_avatar_url FROM users WHERE id = ?1",
                params![id],
                |r| {
                    Ok(r.get::<_, Option<String>>(0)?.map(|discord_id| DiscordLink {
                        discord_id,
                        display_name: r.get(1).ok().flatten(),
                        avatar_url: r.get(2).ok().flatten(),
                    }))
                },
            )
        })
        .await
}

/// 利用者に Discord を後から連携する（§5）。別の利用者に連携済みの Discord アカウントや、別の Discord
/// アカウントに連携済みの利用者は、統合せずに断る（§9）。同じ組み合わせなら何もしない。
///
/// # Errors
/// DB 失敗時 [`DbError`]。断るときは `Ok(Err(LoginRejection::Conflict))`。
pub async fn link_discord(
    db: &Db,
    user_id: &str,
    profile: &crate::discord_link::DiscordProfile,
) -> Result<Result<(), LoginRejection>, DbError> {
    let (user_id, discord_id) = (user_id.to_owned(), profile.id.clone());
    let (display_name, avatar_url) = (profile.display_name.clone(), profile.avatar_url.clone());
    db.writer
        .transaction(move |tx| {
            let current: Option<Option<String>> = query_opt(
                tx,
                "SELECT discord_id FROM users WHERE id = ?1",
                params![user_id],
                |r| r.get(0),
            )?;
            match current {
                None => return Err(DbError::Operation("利用者が見つかりません".to_owned())),
                Some(Some(have)) if have == discord_id => {
                    // 同じアカウントの再連携は、表示名とアイコンだけ新しくする。
                    tx.execute(
                        "UPDATE users SET discord_display_name = ?1, discord_avatar_url = ?2 WHERE id = ?3",
                        params![display_name, avatar_url, user_id],
                    )
                    .map_err(map_sqlite)?;
                    return Ok(Ok(()));
                }
                Some(Some(_)) => return Ok(Err(LoginRejection::Conflict(DISCORD_MISMATCH))),
                Some(None) => {}
            }
            let taken: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM users WHERE discord_id = ?1 AND id != ?2)",
                    params![discord_id, user_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite)?;
            if taken {
                return Ok(Err(LoginRejection::Conflict(DISCORD_TAKEN)));
            }
            tx.execute(
                "UPDATE users SET discord_id = ?1, discord_linked_at = datetime('now','localtime'), \
                 discord_display_name = ?3, discord_avatar_url = ?4, \
                 updated_at = datetime('now','localtime') WHERE id = ?2",
                params![discord_id, user_id, display_name, avatar_url],
            )
            .map_err(map_sqlite)?;
            Ok(Ok(()))
        })
        .await
}

/// Discord 連携を解除した結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlinkOutcome {
    /// 解除した（通知先が Discord だった場合は Web に切り替えた）。
    Unlinked,
    /// もともと連携していない。
    NotLinked,
    /// OIDC の紐付けが無く、解除するとログインできなくなるので断った（§9）。
    NoOtherLogin,
}

/// Discord 連携を解除する。条件は OIDC の紐付け（`sk_account_id`）があることだけ（§9）。
/// 通知先が DM・チャンネルなら、届かなくなるので Web の受信箱へ切り替える。
///
/// # Errors
/// DB 失敗時 [`DbError`]。
pub async fn unlink_discord(db: &Db, user_id: &str) -> Result<UnlinkOutcome, DbError> {
    let user_id = user_id.to_owned();
    db.writer
        .transaction(move |tx| {
            let row: Option<(Option<String>, Option<String>)> = query_opt(
                tx,
                "SELECT discord_id, sk_account_id FROM users WHERE id = ?1",
                params![user_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            match row {
                None | Some((None, _)) => return Ok(UnlinkOutcome::NotLinked),
                Some((Some(_), None)) => return Ok(UnlinkOutcome::NoOtherLogin),
                Some((Some(_), Some(_))) => {}
            }
            tx.execute(
                "UPDATE users SET discord_id = NULL, discord_linked_at = NULL, \
                 discord_display_name = NULL, discord_avatar_url = NULL, \
                 notify_target_type = CASE WHEN notify_target_type IN ('dm', 'channel') THEN 'web' \
                                           ELSE notify_target_type END, \
                 updated_at = datetime('now','localtime') WHERE id = ?1",
                params![user_id],
            )
            .map_err(map_sqlite)?;
            Ok(UnlinkOutcome::Unlinked)
        })
        .await
}

/// 新しい利用者 ID（UUIDv7・小文字の 8-4-4-4-12 形式）。
///
/// # Errors
/// 乱数を得られないとき [`DbError`]。
pub fn new_user_id() -> Result<String, DbError> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes)
        .map_err(|e| DbError::Operation(format!("利用者 ID の乱数: {e}")))?;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    Ok(format_uuid_v7(bytes, millis))
}

/// 乱数 16 バイトの先頭 48 ビットへ UNIX ミリ秒を入れ、版（7）と変種（RFC 9562）を立てる。
fn format_uuid_v7(mut bytes: [u8; 16], millis: u64) -> String {
    for (dst, src) in bytes.iter_mut().zip(millis.to_be_bytes().iter().skip(2)) {
        *dst = *src;
    }
    if let Some(b) = bytes.get_mut(6) {
        *b = (*b & 0x0f) | 0x70;
    }
    if let Some(b) = bytes.get_mut(8) {
        *b = (*b & 0x3f) | 0x80;
    }
    let mut out = String::with_capacity(36);
    for (i, b) in bytes.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        out.push_str(&format!("{b:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use yuuka_test_support::TestDb;

    fn count(db: &TestDb, sql: &str) -> i64 {
        db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// 本人の分と、本人の Bot に紐づく分（ほかの人の発言も）を消し、ほかの人のデータは残す。
    #[tokio::test]
    async fn deleting_a_user_removes_conversations_of_the_user_and_owned_bots() {
        let db = TestDb::migrated();
        db.seed_users(&["u", "other"]);
        db.exec(
            "UPDATE users SET discord_id = '100' WHERE id = 'u';
             INSERT INTO bots (id, user_id, name) VALUES ('mine', 'u', 'm'), ('theirs', 'other', 't');
             INSERT INTO message_logs (id, user_id, bot_id, role, content, guild_id) VALUES
               (1, 'u', 'mine', 'user', 'a', NULL),
               (2, 'guest', 'mine', 'user', 'b', 'g'),
               (3, 'u', 'theirs', 'user', 'c', 'g'),
               (4, '100', 'theirs', 'user', 'd', 'g'),
               (5, 'discord:100', 'theirs', 'user', 'e', 'g'),
               (6, 'other', 'theirs', 'user', 'keep', 'g'),
               (7, 'guest', 'theirs', 'user', 'keep', 'g');
             INSERT INTO message_attachments (message_log_id, name, mime_type, bytes) VALUES
               (1, 'a', 'image/png', x'00'), (6, 'b', 'image/png', x'00');
             INSERT INTO synapses (user_id, bot_id, content) VALUES
               ('u', 'theirs', 'a'), ('guest', 'mine', 'b'), ('other', 'theirs', 'keep');
             INSERT INTO tool_outcomes (user_id, bot_id, tool_name, status) VALUES
               ('u', 'theirs', 't', 'success'), ('guest', 'mine', 't', 'success'),
               ('other', 'theirs', 't', 'success');
             INSERT INTO audit_logs (user_id, action) VALUES ('u', 'auth.login');",
        );
        assert!(delete_user(&db, "u").await.unwrap());

        for (table, left) in [
            ("message_logs", 2),
            ("message_logs WHERE content = 'keep'", 2),
            ("message_attachments", 1),
            ("synapses", 1),
            ("tool_outcomes", 1),
            ("bots", 1),
            ("audit_logs", 1),
        ] {
            let sql = format!("SELECT COUNT(*) FROM {table}");
            assert_eq!(count(&db, &sql), left, "{table}");
        }
        // 居ない利用者では何も消さない。
        assert!(!delete_user(&db, "guest").await.unwrap());
        assert_eq!(count(&db, "SELECT COUNT(*) FROM message_logs"), 2);
    }

    /// 連携中の Discord ID が別の利用者の ID と同じなら、その利用者のデータは消さない。
    #[tokio::test]
    async fn another_user_whose_id_equals_the_discord_id_is_kept() {
        let db = TestDb::migrated();
        db.seed_users(&["u", "100"]);
        db.exec(
            "UPDATE users SET discord_id = '100' WHERE id = 'u';
             INSERT INTO message_logs (user_id, bot_id, role, content) VALUES
               ('u', 'b', 'user', 'a'), ('100', 'b', 'user', 'keep');",
        );
        assert!(delete_user(&db, "u").await.unwrap());
        assert_eq!(count(&db, "SELECT COUNT(*) FROM message_logs"), 1);
        assert_eq!(count(&db, "SELECT COUNT(*) FROM users"), 1);
    }

    #[tokio::test]
    async fn deleting_a_user_removes_timeline_records_and_unshared_files() {
        let db = TestDb::migrated();
        db.seed_users(&["u", "other"]);
        db.exec(
            "INSERT INTO timeline_records (user_id, bot_id, date, recorded_at, type, media_path) VALUES
               ('u', 'b', '2026-12-23', '2026-12-23 10:00:00', 'photo', 'mine.png'),
               ('u', 'b', '2026-12-23', '2026-12-23 10:00:00', 'photo', 'shared.png'),
               ('u', 'b', '2026-12-23', '2026-12-23 10:00:00', 'photo', '../outside.png'),
               ('other', 'b', '2026-12-23', '2026-12-23 10:00:00', 'photo', 'shared.png');
             INSERT INTO day_plan_blocks (user_id, bot_id, date, start_time, end_time, type, title) VALUES
               ('u', 'b', '2026-12-23', '10:00', '11:00', 'task', 'x');",
        );
        let root = tempfile::tempdir().unwrap();
        let media = root.path().join("media");
        std::fs::create_dir(&media).unwrap();
        for file in ["media/mine.png", "media/shared.png", "outside.png"] {
            std::fs::write(root.path().join(file), b"x").unwrap();
        }
        assert!(delete_user_with_media_dir(&db, "u", media.clone())
            .await
            .unwrap());
        assert_eq!(count(&db, "SELECT COUNT(*) FROM timeline_records"), 1);
        assert_eq!(count(&db, "SELECT COUNT(*) FROM day_plan_blocks"), 0);
        assert!(!media.join("mine.png").exists());
        assert!(media.join("shared.png").exists());
        assert!(root.path().join("outside.png").exists());
    }

    #[test]
    fn uuid_v7_has_time_prefix_version_and_variant() {
        let id = format_uuid_v7([0xff; 16], 0x0123_4567_89ab);
        assert_eq!(id, "01234567-89ab-7fff-bfff-ffffffffffff");
        let fresh = new_user_id().unwrap();
        assert_eq!(fresh.len(), 36);
        assert_eq!(fresh.chars().nth(14), Some('7'));
        assert_ne!(fresh, new_user_id().unwrap());
    }

    #[test]
    fn admin_is_matched_by_subject_discord_or_verified_email() {
        let policy = LoginPolicy {
            admin_discord_ids: vec!["100".to_owned()],
            admin_subjects: vec!["sub-admin".to_owned()],
            admin_emails: vec!["Owner@Example.com".to_owned()],
            registration: RegistrationMode::Open,
        };
        let who = |subject: &str, discord: Option<&str>, email: Option<&str>| LoginIdentity {
            subject: subject.to_owned(),
            discord_id: discord.map(str::to_owned),
            email: email.map(str::to_owned),
            username: "u".to_owned(),
        };
        assert!(policy.is_admin(&who("sub-admin", None, None)));
        assert!(policy.is_admin(&who("x", Some("100"), None)));
        assert!(policy.is_admin(&who("x", None, Some("owner@example.com"))));
        assert!(!policy.is_admin(&who("x", Some("200"), Some("other@example.com"))));
        assert!(policy.has_admin());
        assert!(!LoginPolicy::default().has_admin());
    }
}
