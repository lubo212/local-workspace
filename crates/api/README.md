# crates/api

个人工作台的 HTTP API，用 Rust 实现。

此后 API、鉴权、迁移、校验、逾期和任务规则只改这个目录。不要再往 TypeScript API 加功能。前端仍在 `apps/web` 和 `packages/types`。

数据文件仍是现有 SQLite。启动时如果业务表已经在，不会重建表，也不会清库。

```bash
# 在仓库根目录
cargo run --manifest-path crates/api/Cargo.toml
# DATABASE_PATH 默认 tmp/workbench.sqlite
# PORT 默认 8787
# WEB_DIST 指向 apps/web/dist 时同时托管页面
```
