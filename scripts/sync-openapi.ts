/**
 * 从已构建的 createApp() 写出 apps/api/openapi.yaml（与 app.ts 同源）。
 * 用法（仓库根，先 pnpm --filter @goosefs/api build）:
 *   DATABASE_PATH=/tmp/openapi-sync.sqlite node --input-type=module scripts/sync-openapi.ts
 */
import { writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createApp } from "../apps/api/dist/app.js";

const __dirname = dirname(fileURLToPath(import.meta.url));
const outPath = resolve(__dirname, "../apps/api/openapi.yaml");

async function main() {
  const app = createApp();
  const res = await app.request("http://localhost/api/v1/openapi.json");
  if (!res.ok) {
    throw new Error(`openapi.json 失败: ${res.status}`);
  }
  const doc = await res.json();
  const header =
    "# 由 scripts/sync-openapi.ts 自 createApp() 生成（JSON-compatible YAML）；改路由后请重跑。\n";
  writeFileSync(outPath, `${header}${JSON.stringify(doc, null, 2)}\n`, "utf8");
  console.log(`已写入 ${outPath}（paths=${Object.keys(doc.paths ?? {}).length}）`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
