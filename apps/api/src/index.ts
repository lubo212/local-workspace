import { serve } from "@hono/node-server";
import { createApp } from "./app.js";

const port = Number(process.env.PORT ?? 8787);
const app = createApp();

serve({ fetch: app.fetch, port }, (info) => {
  console.log(`API 监听 http://localhost:${info.port}`);
  console.log(`OpenAPI 文档 http://localhost:${info.port}/api/docs`);
});
