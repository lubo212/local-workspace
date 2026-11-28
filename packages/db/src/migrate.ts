import { mkdirSync } from "node:fs";
import { dirname, isAbsolute, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { migrate } from "drizzle-orm/better-sqlite3/migrator";
import { createDb } from "./client.js";

const __dirname = dirname(fileURLToPath(import.meta.url));
/** monorepo 根：packages/db/src → ../../.. */
const repoRoot = resolve(__dirname, "../../..");

function resolveDatabasePath(raw: string): string {
  if (isAbsolute(raw)) {
    return raw;
  }
  return resolve(repoRoot, raw);
}

function main() {
  const databasePath = resolveDatabasePath(
    process.env.DATABASE_PATH ?? "tmp/workbench.sqlite",
  );
  mkdirSync(dirname(databasePath), { recursive: true });

  const { db, sqlite } = createDb(databasePath);
  const migrationsFolder = resolve(__dirname, "../drizzle");

  migrate(db, { migrationsFolder });
  console.log(`迁移完成: ${databasePath}`);
  sqlite.close();
}

main();
