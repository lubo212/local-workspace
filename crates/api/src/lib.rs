//! 个人工作台 API。
//!
//! 此后 API、鉴权、迁移和任务规则只改这个 crate，不再往 TypeScript API 加功能。

mod agents;
mod auth;
mod catalog;
mod catalog_assets;
mod chat;
mod chat_queue;
mod drafts;
mod project_chat;
mod squad;
mod voice;
pub mod db;
mod error;
pub mod http;
mod store;
mod task_attachments;
mod time;

pub use error::Fail;
pub use http::router;
