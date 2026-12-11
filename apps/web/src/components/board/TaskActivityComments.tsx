import { useCallback, useEffect, useMemo, useState } from "react";
import {
  UI_COPY,
  type TaskActivityDto,
  type TaskCommentDto,
} from "@goosefs/types";
import { api } from "../../api/client";
import { formatActivityText, formatActivityTime } from "./activityFormat";

const REACTION_EMOJIS = ["👍", "❤️", "😄", "🎉", "👀"] as const;

type Tab = "all" | "activity" | "comments";

type Props = {
  taskId: string;
  tab: Tab;
  /** 任务字段变更后递增，触发活动刷新 */
  refreshToken?: number;
  /** 已交给智能体时，评论会作为下一轮提示接回同一场会话 */
  assignedAgent?: boolean;
};

export function TaskActivityComments({
  taskId,
  tab,
  refreshToken = 0,
  assignedAgent = false,
}: Props) {
  const [activities, setActivities] = useState<TaskActivityDto[]>([]);
  const [comments, setComments] = useState<TaskCommentDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [replyTo, setReplyTo] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editBody, setEditBody] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const [acts, cmts] = await Promise.all([
        api.activities(taskId),
        api.comments(taskId),
      ]);
      setActivities(acts);
      setComments(cmts);
    } catch (err) {
      setError(err instanceof Error ? err.message : "加载失败");
    } finally {
      setLoading(false);
    }
  }, [taskId]);

  useEffect(() => {
    void load();
  }, [load, refreshToken]);

  const byCreatedAsc = (a: { createdAt: string }, b: { createdAt: string }) =>
    a.createdAt < b.createdAt ? -1 : a.createdAt > b.createdAt ? 1 : 0;

  // 评论正序：旧在上、新在下（与底部输入框对齐）
  const topLevel = useMemo(
    () =>
      comments
        .filter((c) => c.parentId === null)
        .slice()
        .sort(byCreatedAsc),
    [comments],
  );
  const repliesByParent = useMemo(() => {
    const map = new Map<string, TaskCommentDto[]>();
    for (const c of comments) {
      if (!c.parentId) continue;
      const list = map.get(c.parentId) ?? [];
      list.push(c);
      map.set(c.parentId, list);
    }
    for (const [, list] of map) list.sort(byCreatedAsc);
    return map;
  }, [comments]);

  const mixed = useMemo(() => {
    type Item =
      | { kind: "activity"; at: string; activity: TaskActivityDto }
      | { kind: "comment"; at: string; comment: TaskCommentDto };
    const items: Item[] = [
      ...activities.map((activity) => ({
        kind: "activity" as const,
        at: activity.createdAt,
        activity,
      })),
      ...topLevel.map((comment) => ({
        kind: "comment" as const,
        at: comment.createdAt,
        comment,
      })),
    ];
    items.sort((a, b) => (a.at < b.at ? -1 : a.at > b.at ? 1 : 0));
    return items;
  }, [activities, topLevel]);

  const submitComment = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.createComment(taskId, {
        bodyMd: draft,
        parentId: replyTo,
      });
      setDraft("");
      setReplyTo(null);
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "发表失败");
    } finally {
      setBusy(false);
    }
  };

  const saveEdit = async (commentId: string) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.patchComment(taskId, commentId, { bodyMd: editBody });
      setEditingId(null);
      setEditBody("");
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "保存失败");
    } finally {
      setBusy(false);
    }
  };

  const removeComment = async (commentId: string) => {
    if (busy) return;
    if (!window.confirm("确定删除这条评论？")) return;
    setBusy(true);
    setError(null);
    try {
      await api.deleteComment(taskId, commentId);
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "删除失败");
    } finally {
      setBusy(false);
    }
  };

  const toggleReaction = async (comment: TaskCommentDto, emoji: string) => {
    const existing = comment.reactions.find((r) => r.emoji === emoji);
    try {
      const next =
        existing?.reactedByMe
          ? await api.removeReaction(taskId, comment.id, emoji)
          : await api.addReaction(taskId, comment.id, emoji);
      setComments((prev) =>
        prev.map((c) => (c.id === next.id ? next : c)),
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : "反应失败");
    }
  };

  const renderActivity = (activity: TaskActivityDto) => (
    <li key={`a-${activity.id}`} className="activity-item">
      <p className="activity-text">{formatActivityText(activity)}</p>
      <time className="activity-time" dateTime={activity.createdAt}>
        {formatActivityTime(activity.createdAt)}
      </time>
    </li>
  );

  const renderComment = (comment: TaskCommentDto, isReply = false) => {
    const replies = repliesByParent.get(comment.id) ?? [];
    return (
      <li
        key={`c-${comment.id}`}
        className={`comment-item${isReply ? " is-reply" : ""}`}
      >
        <div className="comment-meta">
          <span className="comment-author">{comment.authorAccount}</span>
          <time className="comment-time" dateTime={comment.createdAt}>
            {formatActivityTime(comment.createdAt)}
          </time>
          {comment.editedAt ? (
            <span className="comment-edited">{UI_COPY.edited}</span>
          ) : null}
        </div>

        {editingId === comment.id ? (
          <div className="comment-edit">
            <textarea
              className="comment-textarea"
              value={editBody}
              onChange={(e) => setEditBody(e.target.value)}
              rows={3}
            />
            <div className="comment-actions">
              <button
                type="button"
                className="btn-text"
                disabled={busy}
                onClick={() => void saveEdit(comment.id)}
              >
                {UI_COPY.save}
              </button>
              <button
                type="button"
                className="btn-text"
                onClick={() => {
                  setEditingId(null);
                  setEditBody("");
                }}
              >
                {UI_COPY.cancel}
              </button>
            </div>
          </div>
        ) : (
          <div className="comment-body">
            {comment.bodyMd.trim() ? comment.bodyMd : "（空评论）"}
          </div>
        )}

        <div className="comment-reactions" role="group" aria-label="表情反应">
          {REACTION_EMOJIS.map((emoji) => {
            const found = comment.reactions.find((r) => r.emoji === emoji);
            return (
              <button
                key={emoji}
                type="button"
                className={`reaction-chip${found?.reactedByMe ? " is-mine" : ""}`}
                aria-pressed={!!found?.reactedByMe}
                onClick={() => void toggleReaction(comment, emoji)}
              >
                <span aria-hidden>{emoji}</span>
                {found && found.count > 0 ? (
                  <span className="reaction-count">{found.count}</span>
                ) : null}
              </button>
            );
          })}
        </div>

        <div className="comment-actions">
          {!isReply ? (
            <button
              type="button"
              className="btn-text"
              onClick={() => {
                setReplyTo(comment.id);
                setDraft("");
              }}
            >
              {UI_COPY.reply}
            </button>
          ) : null}
          {comment.canEdit ? (
            <>
              <button
                type="button"
                className="btn-text"
                onClick={() => {
                  setEditingId(comment.id);
                  setEditBody(comment.bodyMd);
                }}
              >
                {UI_COPY.edit}
              </button>
              <button
                type="button"
                className="btn-text btn-danger-text"
                disabled={busy}
                onClick={() => void removeComment(comment.id)}
              >
                {UI_COPY.delete}
              </button>
            </>
          ) : null}
        </div>

        {replies.length > 0 ? (
          <ul className="comment-replies">
            {replies.map((reply) => renderComment(reply, true))}
          </ul>
        ) : null}
      </li>
    );
  };

  const showComposer = tab === "comments" || tab === "all";

  return (
    <div className="task-collab">
      {error ? <p className="task-collab-error">{error}</p> : null}
      {loading ? (
        <p className="task-collab-empty">加载中…</p>
      ) : (
        <>
          {tab === "all" ? (
            <ul className="collab-list">
              {mixed.length === 0 ? (
                <li className="task-collab-empty">{UI_COPY.noActivity}</li>
              ) : (
                mixed.map((item) =>
                  item.kind === "activity"
                    ? renderActivity(item.activity)
                    : renderComment(item.comment),
                )
              )}
            </ul>
          ) : null}

          {tab === "activity" ? (
            <ul className="collab-list activity-list">
              {activities.length === 0 ? (
                <li className="task-collab-empty">{UI_COPY.noActivity}</li>
              ) : (
                activities.map(renderActivity)
              )}
            </ul>
          ) : null}

          {tab === "comments" ? (
            <ul className="collab-list comment-list">
              {topLevel.length === 0 ? (
                <li className="task-collab-empty">{UI_COPY.noComments}</li>
              ) : (
                topLevel.map((c) => renderComment(c))
              )}
            </ul>
          ) : null}

          {showComposer ? (
            <div className="comment-composer">
              {replyTo ? (
                <div className="comment-reply-banner">
                  <span>回复中</span>
                  <button
                    type="button"
                    className="btn-text"
                    onClick={() => setReplyTo(null)}
                  >
                    {UI_COPY.cancel}
                  </button>
                </div>
              ) : null}
              {assignedAgent && !replyTo ? (
                <p className="prop-hint">{UI_COPY.agentSessionHint}</p>
              ) : null}
              <textarea
                className="comment-textarea"
                placeholder={
                  assignedAgent
                    ? UI_COPY.agentCommentPlaceholder
                    : UI_COPY.commentPlaceholder
                }
                value={draft}
                onChange={(e) => setDraft(e.target.value)}
                rows={3}
                aria-label={UI_COPY.comments}
              />
              <button
                type="button"
                className="btn-primary btn-compact"
                disabled={busy}
                onClick={() => void submitComment()}
              >
                {busy ? "提交中…" : UI_COPY.sendComment}
              </button>
            </div>
          ) : null}
        </>
      )}
    </div>
  );
}
