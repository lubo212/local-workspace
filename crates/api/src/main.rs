use std::path::PathBuf;

use goosefs_api::db;
use goosefs_api::http;

#[tokio::main]
async fn main() {
    let database_path =
        std::env::var("DATABASE_PATH").unwrap_or_else(|_| "tmp/workbench.sqlite".to_string());
    let port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(8787);
    let web_dist = std::env::var("WEB_DIST").ok().filter(|value| !value.is_empty()).map(|value| {
        let path = PathBuf::from(&value);
        if path.is_absolute() {
            path
        } else {
            db::repo_root().join(path)
        }
    });
    if let Some(dist) = &web_dist {
        if dist.exists() {
            println!("静态 Web: {}", dist.display());
        }
    }
    let db = db::open(&database_path).unwrap_or_else(|err| {
        eprintln!("打开数据库失败: {}", err.message);
        std::process::exit(1);
    });
    println!("附件目录: {}", db.attachment_root.display());
    if let Err(err) = http::serve(db, web_dist, port).await {
        eprintln!("服务退出: {err}");
        std::process::exit(1);
    }
}
