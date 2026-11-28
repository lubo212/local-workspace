import { journalEntries, type WorkbenchDb } from "@goosefs/db";
import { and, asc, desc, eq, isNull } from "drizzle-orm";
import { newId, nowIso } from "../lib/util.js";

export type JournalEntryDto = {
  id: string;
  entryDay: string;
  bodyMd: string;
  sortOrder: number;
  createdAt: string;
  updatedAt: string;
};

function mapEntry(row: typeof journalEntries.$inferSelect): JournalEntryDto {
  return {
    id: row.id,
    entryDay: row.entryDay,
    bodyMd: row.bodyMd,
    sortOrder: row.sortOrder,
    createdAt: row.createdAt,
    updatedAt: row.updatedAt,
  };
}

export function listJournalByDay(
  db: WorkbenchDb,
  workspaceId: string,
  entryDay: string,
): JournalEntryDto[] {
  return db
    .select()
    .from(journalEntries)
    .where(
      and(
        eq(journalEntries.workspaceId, workspaceId),
        eq(journalEntries.entryDay, entryDay),
        isNull(journalEntries.deletedAt),
      ),
    )
    .orderBy(asc(journalEntries.sortOrder), desc(journalEntries.createdAt))
    .all()
    .map(mapEntry);
}

export function listJournalDays(
  db: WorkbenchDb,
  workspaceId: string,
  limit = 30,
): string[] {
  const rows = db
    .select({ entryDay: journalEntries.entryDay })
    .from(journalEntries)
    .where(
      and(
        eq(journalEntries.workspaceId, workspaceId),
        isNull(journalEntries.deletedAt),
      ),
    )
    .orderBy(desc(journalEntries.entryDay))
    .all();
  const seen = new Set<string>();
  const days: string[] = [];
  for (const row of rows) {
    if (seen.has(row.entryDay)) continue;
    seen.add(row.entryDay);
    days.push(row.entryDay);
    if (days.length >= limit) break;
  }
  return days;
}

/** Recent days' entries flattened (day-aggregated UI groups client-side). */
export function listJournalRecent(
  db: WorkbenchDb,
  workspaceId: string,
  dayLimit = 30,
): { days: string[]; entries: JournalEntryDto[] } {
  const days = listJournalDays(db, workspaceId, dayLimit);
  const entries: JournalEntryDto[] = [];
  for (const day of days) {
    entries.push(...listJournalByDay(db, workspaceId, day));
  }
  return { days, entries };
}

export function createJournalEntry(
  db: WorkbenchDb,
  workspaceId: string,
  bodyMd: string,
  entryDay: string,
): JournalEntryDto {
  const createdAt = nowIso();
  const id = newId();
  const existing = listJournalByDay(db, workspaceId, entryDay);
  const sortOrder = existing.length;
  db.insert(journalEntries)
    .values({
      id,
      workspaceId,
      entryDay,
      bodyMd,
      sortOrder,
      createdAt,
      updatedAt: createdAt,
    })
    .run();
  return {
    id,
    entryDay,
    bodyMd,
    sortOrder,
    createdAt,
    updatedAt: createdAt,
  };
}

export function softDeleteJournalEntry(
  db: WorkbenchDb,
  workspaceId: string,
  entryId: string,
): boolean {
  const row = db
    .select()
    .from(journalEntries)
    .where(
      and(
        eq(journalEntries.id, entryId),
        eq(journalEntries.workspaceId, workspaceId),
        isNull(journalEntries.deletedAt),
      ),
    )
    .get();
  if (!row) return false;
  db.update(journalEntries)
    .set({ deletedAt: nowIso(), updatedAt: nowIso() })
    .where(eq(journalEntries.id, entryId))
    .run();
  return true;
}

/** Asia/Shanghai calendar day YYYY-MM-DD */
export function todayInShanghai(now = new Date()): string {
  return new Intl.DateTimeFormat("en-CA", {
    timeZone: "Asia/Shanghai",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).format(now);
}
