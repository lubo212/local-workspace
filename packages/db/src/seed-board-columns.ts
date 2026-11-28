import { BOARD_COLUMN_SEED } from "@goosefs/types";
import { eq } from "drizzle-orm";
import type { WorkbenchDb } from "./client.js";
import { boardColumns } from "./schema.js";

/** 为工作区插入默认五列（积压/待办/进行中/完毕/取消）；已存在则跳过 */
export function seedBoardColumns(
  db: WorkbenchDb,
  workspaceId: string,
  idFactory: () => string,
): void {
  const existing = db
    .select({ key: boardColumns.key })
    .from(boardColumns)
    .where(eq(boardColumns.workspaceId, workspaceId))
    .all();

  if (existing.length > 0) {
    return;
  }

  const nowRows = BOARD_COLUMN_SEED.map((col) => ({
    id: idFactory(),
    workspaceId,
    key: col.key,
    name: col.name,
    sortOrder: col.sortOrder,
  }));

  db.insert(boardColumns).values(nowRows).run();
}
