import { mkdirSync } from "node:fs";
import { dirname, isAbsolute, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { migrate } from "drizzle-orm/better-sqlite3/migrator";
import {
  createDb,
  seedDemoIfEmpty,
  workspaces,
  type WorkbenchDb,
} from "@goosefs/db";
import { eq } from "drizzle-orm";
import {
  purgeExpiredSessions,
  upgradeStubPasswords,
} from "./services/auth.js";

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, "../../..");
const dbPackageRoot = resolve(__dirname, "../../../packages/db");

function resolveDatabasePath(raw: string): string {
  if (isAbsolute(raw)) return raw;
  return resolve(repoRoot, raw);
}

let cached: {
  db: WorkbenchDb;
  workspaceId: string;
  userId: string;
} | null = null;

export function getDb(): {
  db: WorkbenchDb;
  workspaceId: string;
  /** 工作区属主；评论等业务仍可被请求鉴权用户覆盖 */
  userId: string;
} {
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

  upgradeStubPasswords(db);
  purgeExpiredSessions(db);

  const ws = db
    .select()
    .from(workspaces)
    .where(eq(workspaces.id, workspaceId))
    .get();
  if (!ws) {
    throw new Error("工作区不存在");
  }

  cached = { db, workspaceId, userId: ws.userId };
  return cached;
}
