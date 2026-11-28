import { existsSync, readFileSync } from "node:fs";
import { join, extname } from "node:path";
import { serve } from "@hono/node-server";
import { createApp } from "./app.js";
import { getDb } from "./db.js";

const port = Number(process.env.PORT ?? 8787);
// 启动时 migrate + 演示种子，避免首个业务请求才建库
getDb();
const app = createApp();

const webDist = process.env.WEB_DIST;
if (webDist && existsSync(webDist)) {
  const mime: Record<string, string> = {
    ".html": "text/html; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".svg": "image/svg+xml",
    ".png": "image/png",
    ".ico": "image/x-icon",
    ".json": "application/json",
    ".woff2": "font/woff2",
  };

  app.get("*", (c) => {
    const url = new URL(c.req.url);
    if (url.pathname.startsWith("/api")) {
      return c.notFound();
    }
    let rel = url.pathname === "/" ? "/index.html" : url.pathname;
    let filePath = join(webDist, rel);
    if (!existsSync(filePath) || !extname(filePath)) {
      filePath = join(webDist, "index.html");
      rel = "/index.html";
    }
    if (!existsSync(filePath)) {
      return c.notFound();
    }
    const body = readFileSync(filePath);
    const type = mime[extname(filePath)] ?? "application/octet-stream";
    return c.body(body, 200, { "Content-Type": type });
  });

  console.log(`静态 Web: ${webDist}`);
}

serve({ fetch: app.fetch, port }, (info) => {
  console.log(`服务监听 http://0.0.0.0:${info.port}`);
  console.log(`健康检查 http://127.0.0.1:${info.port}/api/v1/health`);
  console.log(`OpenAPI 文档 http://127.0.0.1:${info.port}/api/docs`);
});
