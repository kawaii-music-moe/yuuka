//! yuuka-orchestrator — 会話オーケストレーション（秘書ターン処理・現行 `gemini.ts` 上位層／P1-2）。
//!
//! [`yuuka_gemini`] の function-calling ループ（純 API クライアント + ツール往復）の**上に**乗る層で、
//! Node `gemini.ts` の `processMessage`（systemInstruction 組立・会話ログ・ペルソナ・ユーザー鍵復号・
//! ツールレジストリ snapshot）を移植する。[`ChatEngine`] は `/ws/chat`（デスクトップ）と Discord の
//! [`yuuka_discord::TurnProcessor`] の**双方から共有**される会話の中核。
//!
//! DAG: `orchestrator → {gemini, tools, discord(DTO), crypto, web(Db), db, core}`。

pub mod assistant_config;
pub mod bot_attr_routes;
pub mod bot_repo;
pub mod bot_routes;
pub mod calendar_prompt;
pub mod context_note;
pub mod discord_live;
pub mod discord_ports;
pub mod embed_recover;
pub mod engine;
pub mod guild_prompt;
mod llm_settings;
pub mod member_routes;
pub mod memory_routes;
pub mod memory_tools;
pub mod message_log;
pub mod module_catalog;
pub mod persona;
pub mod preset;
pub mod receipt_extract;
mod route_util;
pub mod share_routes;
pub mod synapse_extract;
pub mod synapse_maintain;
pub mod synapse_recall;
pub mod synapse_repo;
pub mod system_prompt;
pub mod tool_outcome;
pub mod tool_outcome_repo;
pub mod turn_plan;
pub mod user;

pub use bot_attr_routes::{
    routes as bot_attribute_routes, routes_with as bot_attribute_routes_with,
};
pub use bot_routes::{
    routes as bot_management_routes, routes_with as bot_management_routes_with, BotViewRuntime,
    NullBotViewRuntime,
};
pub use discord_live::{DiscordBotUser, DiscordLive, GuildEntry, GuildOptions, NullDiscordLive};
pub use discord_ports::{DbBotDirectory, DbMembership, InMemoryRateLimiter};
pub use engine::{Channel, ChatEngine, GeminiFactory, RealGeminiFactory, TurnPermit};
pub use member_routes::{
    routes as member_request_routes, routes_with as member_request_routes_with, NullMemberDmSender,
};
pub use memory_routes::routes_with as memory_routes_with;
pub use memory_tools::tools as memory_tools;
pub use receipt_extract::{ReceiptDraft, ReceiptExtractError};
pub use share_routes::{
    routes as bot_share_routes, routes_with as bot_share_routes_with, NullShareInviteDm,
};
pub use synapse_maintain::{MemoryLlm, NullMemoryLlm};
pub use synapse_recall::RecallSettings;
pub use synapse_repo::ScopeKey as MemoryScope;
pub use tool_outcome::DbToolOutcomeSink;
