import Database from "better-sqlite3";
import { drizzle, type BetterSQLite3Database } from "drizzle-orm/better-sqlite3";
import * as schema from "./schema.js";

export type WorkbenchDb = BetterSQLite3Database<typeof schema>;
type SqliteHandle = InstanceType<typeof Database>;

export function createDb(databasePath: string): {
  db: WorkbenchDb;
  sqlite: SqliteHandle;
} {
  const sqlite = new Database(databasePath);
  sqlite.pragma("journal_mode = WAL");
  sqlite.pragma("busy_timeout = 5000");
  sqlite.pragma("foreign_keys = ON");

  const db = drizzle(sqlite, { schema });
  return { db, sqlite };
}
