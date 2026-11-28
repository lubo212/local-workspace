import { createHash, randomBytes, scryptSync, timingSafeEqual } from "node:crypto";
import { sessions, users, type WorkbenchDb } from "@goosefs/db";
import { eq, lt } from "drizzle-orm";
import { newId, nowIso } from "../lib/util.js";

/** 旧演示种子占位哈希；启动时升级为真实 scrypt */
export const STUB_PASSWORD_HASH = "phase2-demo-not-for-auth";

const SCRYPT_KEYLEN = 64;
const SESSION_DAYS = 30;

export function hashPassword(password: string, salt?: Buffer): string {
  const s = salt ?? randomBytes(16);
  const hash = scryptSync(password, s, SCRYPT_KEYLEN);
  return `scrypt$${s.toString("base64")}$${hash.toString("base64")}`;
}

export function verifyPassword(password: string, stored: string): boolean {
  if (!stored.startsWith("scrypt$")) return false;
  const parts = stored.split("$");
  if (parts.length !== 3) return false;
  const salt = Buffer.from(parts[1]!, "base64");
  const expected = Buffer.from(parts[2]!, "base64");
  const actual = scryptSync(password, salt, expected.length);
  if (actual.length !== expected.length) return false;
  return timingSafeEqual(actual, expected);
}

export function hashToken(rawToken: string): string {
  return createHash("sha256").update(rawToken).digest("hex");
}

function sessionExpiryIso(): string {
  const d = new Date();
  d.setUTCDate(d.getUTCDate() + SESSION_DAYS);
  return d.toISOString();
}

/** 将 stub 密码升级为可登录哈希（默认账号 demo / 密码 demo，可用 AUTH_BOOTSTRAP_PASSWORD 覆盖） */
export function upgradeStubPasswords(db: WorkbenchDb): void {
  const password = process.env.AUTH_BOOTSTRAP_PASSWORD ?? "demo";
  const rows = db.select().from(users).all();
  for (const row of rows) {
    if (row.passwordHash !== STUB_PASSWORD_HASH) continue;
    db.update(users)
      .set({ passwordHash: hashPassword(password) })
      .where(eq(users.id, row.id))
      .run();
    console.log(`已升级账号「${row.account}」的占位密码哈希`);
  }
}

export type AuthUser = {
  id: string;
  account: string;
};

export function login(
  db: WorkbenchDb,
  account: string,
  password: string,
): { token: string; user: AuthUser; expiresAt: string } | null {
  const trimmed = account.trim();
  if (!trimmed || !password) return null;

  const user = db
    .select()
    .from(users)
    .where(eq(users.account, trimmed))
    .get();
  if (!user) return null;

  let hash = user.passwordHash;
  if (hash === STUB_PASSWORD_HASH) {
    const bootstrap = process.env.AUTH_BOOTSTRAP_PASSWORD ?? "demo";
    if (password !== bootstrap) return null;
    hash = hashPassword(password);
    db.update(users)
      .set({ passwordHash: hash })
      .where(eq(users.id, user.id))
      .run();
  } else if (!verifyPassword(password, hash)) {
    return null;
  }

  const rawToken = randomBytes(32).toString("base64url");
  const expiresAt = sessionExpiryIso();
  db.insert(sessions)
    .values({
      id: newId(),
      userId: user.id,
      tokenHash: hashToken(rawToken),
      expiresAt,
    })
    .run();

  return {
    token: rawToken,
    user: { id: user.id, account: user.account },
    expiresAt,
  };
}

export function logout(db: WorkbenchDb, rawToken: string | null): void {
  if (!rawToken) return;
  db.delete(sessions).where(eq(sessions.tokenHash, hashToken(rawToken))).run();
}

export function resolveSession(
  db: WorkbenchDb,
  rawToken: string | null,
): AuthUser | null {
  if (!rawToken) return null;
  const row = db
    .select({
      sessionId: sessions.id,
      expiresAt: sessions.expiresAt,
      userId: users.id,
      account: users.account,
    })
    .from(sessions)
    .innerJoin(users, eq(sessions.userId, users.id))
    .where(eq(sessions.tokenHash, hashToken(rawToken)))
    .get();
  if (!row) return null;
  if (row.expiresAt < nowIso()) {
    db.delete(sessions).where(eq(sessions.id, row.sessionId)).run();
    return null;
  }
  return { id: row.userId, account: row.account };
}

export function refreshSession(
  db: WorkbenchDb,
  rawToken: string | null,
): { token: string; user: AuthUser; expiresAt: string } | null {
  const user = resolveSession(db, rawToken);
  if (!user || !rawToken) return null;
  logout(db, rawToken);
  const next = randomBytes(32).toString("base64url");
  const expiresAt = sessionExpiryIso();
  db.insert(sessions)
    .values({
      id: newId(),
      userId: user.id,
      tokenHash: hashToken(next),
      expiresAt,
    })
    .run();
  return { token: next, user, expiresAt };
}

export function purgeExpiredSessions(db: WorkbenchDb): void {
  db.delete(sessions).where(lt(sessions.expiresAt, nowIso())).run();
}

export function bearerFromHeader(header: string | undefined): string | null {
  if (!header) return null;
  const m = /^Bearer\s+(.+)$/i.exec(header.trim());
  return m?.[1]?.trim() || null;
}
