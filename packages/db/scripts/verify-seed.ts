import { randomUUID } from "node:crypto";
import { unlinkSync } from "node:fs";
import { resolve } from "node:path";
import { migrate } from "drizzle-orm/better-sqlite3/migrator";
import { BOARD_COLUMN_SEED } from "@goosefs/types";
import {
  boardColumns,
  createDb,
  seedBoardColumns,
  users,
  workspaces,
} from "../dist/index.js";

const path = "/tmp/goosefs-seed-test.sqlite";
for (const p of [path, `${path}-wal`, `${path}-shm`]) {
  try {
    unlinkSync(p);
  } catch {
    /* ignore */
  }
}

const { db, sqlite } = createDb(path);
migrate(db, { migrationsFolder: resolve(import.meta.dirname, "../drizzle") });

const now = new Date().toISOString();
const userId = randomUUID();
const wsId = randomUUID();
db.insert(users)
  .values({ id: userId, account: "demo", passwordHash: "x", createdAt: now })
  .run();
db.insert(workspaces)
  .values({ id: wsId, userId, name: "默认工作区", createdAt: now })
  .run();
seedBoardColumns(db, wsId, () => randomUUID());
seedBoardColumns(db, wsId, () => randomUUID());
const cols = db.select().from(boardColumns).all();
console.log(cols.map((c) => `${c.sortOrder}:${c.key}:${c.name}`).join("\n"));
if (cols.length !== BOARD_COLUMN_SEED.length) {
  throw new Error(`expected ${BOARD_COLUMN_SEED.length} got ${cols.length}`);
}
console.log("seed ok");
sqlite.close();
