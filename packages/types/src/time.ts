/** 产品默认时区：逾期/日记等日历日一律按此时区。 */
export const APP_TIME_ZONE = "Asia/Shanghai";

/**
 * 将 Date 或 ISO/日期字符串转为 Asia/Shanghai 的 YYYY-MM-DD。
 * 纯日期 `YYYY-MM-DD` 视为该日历日（不再做时区偏移）。
 */
export function calendarDayInShanghai(input: Date | string = new Date()): string {
  if (typeof input === "string") {
    const trimmed = input.trim();
    if (/^\d{4}-\d{2}-\d{2}$/.test(trimmed)) return trimmed;
  }
  const date = typeof input === "string" ? new Date(input) : input;
  if (Number.isNaN(date.getTime())) {
    if (typeof input === "string" && /^\d{4}-\d{2}-\d{2}/.test(input)) {
      return input.slice(0, 10);
    }
    return "";
  }
  return new Intl.DateTimeFormat("en-CA", {
    timeZone: APP_TIME_ZONE,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).format(date);
}

/**
 * 到期日是否逾期：仅当 due 的上海日历日 **严格早于** 今天。
 * 到期日 == 今天 → 不算逾期。
 */
export function isDueDateOverdue(
  dueAt: string | null | undefined,
  now: Date = new Date(),
): boolean {
  if (!dueAt) return false;
  const dueDay = calendarDayInShanghai(dueAt);
  const today = calendarDayInShanghai(now);
  return Boolean(dueDay && today && dueDay < today);
}
