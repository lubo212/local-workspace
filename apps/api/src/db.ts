import { mkdirSync } from "node:fs";
import { dirname, isAbsolute, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { migrate } from "drizzle-orm/better-sqlite3/migrator";
import {
  createDb,
  seedDemoIfEmpty,
  type WorkbenchDb,
} from "@goosefs/db";

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, "../../..");
const dbPackageRoot = resolve(__dirname, "../../../packages/db");

function resolveDatabasePath(raw: string): string {
  if (isAbsolute(raw)) return raw;
  return resolve(repoRoot, raw);
}

let cached: { db: WorkbenchDb; workspaceId: string } | null = null;

export function getDb(): { db: WorkbenchDb; workspaceId: string } {
  if (cached) return cached;

  const databasePath = resolveDatabasePath(
    process.env.DATABASE_PATH ?? "tmp/workbench.sqlite",
  );
  mkdirSync(dirname(databasePath), { recursive: true });

  const { db } = createDb(databasePath);
  const migrationsFolder = resolve(dbPackageRoot, "drizzle");
  migrate(db, { migrationsFolder });

  const { workspaceId, seeded } = seedDemoIfEmpty(db);
  if (seeded) {
    console.log(`演示数据已写入: ${databasePath}`);
  }

  cached = { db, workspaceId };
  return cached;
}
