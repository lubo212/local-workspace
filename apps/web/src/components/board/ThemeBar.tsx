import { useState } from "react";
import { useSearchParams } from "react-router-dom";
import { ChevronDown, Plus, Trash2 } from "lucide-react";
import { Alert, BezelButton, DefaultInput, LinkButton, TextArea } from "@shadeui/ui";
import type { TaskDto, ThemeDto } from "@goosefs/types";
import { api } from "../../api/client";
import { WorkItemDescriptionField } from "../WorkItemDescriptionField";

export function useThemeSelection(themes: ThemeDto[]) {
  const [params, setParams] = useSearchParams();
  const matched =
    themes.find((theme) => theme.id === params.get("theme")) ?? null;
  const focused = matched && !matched.isDefault ? matched : null;
  const select = (themeId: string | null) => {
    const next = new URLSearchParams(params);
    if (themeId) next.set("theme", themeId);
    else next.delete("theme");
    setParams(next, { replace: true });
  };
  return {
    aggregate: focused === null,
    selected: focused,
    label: focused ? focused.name : "默认",
    focusThemeId: focused ? focused.id : null,
    select,
  };
}

type Props = {
  projectId: string;
  themes: ThemeDto[];
  tasks: TaskDto[];
  /** 空表示停在「默认」，展开全部主题。 */
  selectedThemeId: string | null;
  onSelect: (themeId: string | null) => void;
  onChanged: () => Promise<void>;
};

export function ThemeBar({
  projectId,
  themes,
  tasks,
  selectedThemeId,
  onSelect,
  onChanged,
}: Props) {
  const fallback = themes.find((theme) => theme.isDefault) ?? null;
  const selected =
    themes.find((theme) => theme.id === selectedThemeId) ?? fallback;
  const onDefault = !selected || selected.isDefault;
  const [draft, setDraft] = useState<{
    theme: ThemeDto | null;
    name: string;
    description: string;
    scenarios: string;
  } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [pendingDelete, setPendingDelete] = useState<ThemeDto | null>(null);

  const openEditor = (theme: ThemeDto | null) => {
    setError(null);
    setDraft({
      theme,
      name: theme?.name ?? "",
      description: theme?.description ?? "",
      scenarios: theme?.scenarios ?? "",
    });
  };

  const submit = async () => {
    if (!draft || busy) return;
    const name = draft.name.trim();
    if (!name) {
      setError("请填写主题名称");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const fields = { description: draft.description, scenarios: draft.scenarios };
      const created = draft.theme
        ? null
        : await api.createTheme(projectId, { name, ...fields });
      if (draft.theme) {
        await api.patchTheme(draft.theme.id, draft.theme.isDefault ? fields : { name, ...fields });
      }
      setDraft(null);
      await onChanged();
      if (created) onSelect(created.id);
    } catch (err) {
      setError(err instanceof Error ? err.message : "保存主题失败");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="theme-bar-wrap">
      <div className="theme-bar" role="tablist" aria-label="任务主题">
        {themes.map((theme) => {
          const current = onDefault ? theme.isDefault : theme.id === selected?.id;
          return (
            <button
              key={theme.id}
              type="button"
              role="tab"
              aria-selected={current}
              className={`theme-chip${current ? " is-current" : ""}`}
              disabled={busy}
              onClick={() => {
                setDraft(null);
                setError(null);
                onSelect(theme.isDefault ? null : theme.id);
              }}
            >
              {theme.name}
            </button>
          );
        })}
        <button
          type="button"
          className="theme-add"
          disabled={busy}
          onClick={() => openEditor(null)}
        >
          <Plus size={14} aria-hidden />
          主题
        </button>
        {selected ? (
          <button
            type="button"
            className="theme-text-btn"
            disabled={busy}
            onClick={() => openEditor(selected)}
          >
            编辑主题
          </button>
        ) : null}
        {!onDefault && selected ? (
          <button
            type="button"
            className="theme-text-btn is-danger"
            disabled={busy}
            onClick={() => {
              setDraft(null);
              setError(null);
              setPendingDelete(selected);
            }}
          >
            <Trash2 size={14} aria-hidden />
            删除
          </button>
        ) : null}
      </div>

      {draft ? (
        <form
          className="theme-editor"
          onSubmit={(event) => {
            event.preventDefault();
            void submit();
          }}
        >
          <DefaultInput
            size="sm"
            headerLabel="主题名称"
            showHeaderLabel
            value={draft.name}
            placeholder="主题名称"
            maxLength={40}
            required
            autoFocus={!draft.theme?.isDefault}
            error={Boolean(error && !draft.name.trim())}
            aria-invalid={Boolean(error && !draft.name.trim())}
            disabled={busy || draft.theme?.isDefault}
            onChange={(event) => setDraft({ ...draft, name: event.target.value })}
          />
          <WorkItemDescriptionField
            key={draft.theme?.id ?? "new"}
            kind="theme"
            value={draft.description}
            onChange={(description) => setDraft({ ...draft, description })}
            required={!draft.theme}
            autoFocus={draft.theme?.isDefault}
            disabled={busy}
          />
          <TextArea
            headerLabel="适用场景"
            showHeaderLabel
            value={draft.scenarios}
            placeholder="例如：客户环境性能排查、扩容和升级"
            rows={2}
            maxLength={2000}
            disabled={busy}
            onChange={(event) => setDraft({ ...draft, scenarios: event.target.value })}
          />
          {error ? (
            <Alert status="error" variant="outline" size="sm" title={error} showClose={false} />
          ) : null}
          <div className="theme-editor-actions">
            <BezelButton
              type="submit"
              color="slate"
              size="sm"
              label={busy ? "提交中…" : "确定"}
              disabled={busy}
            />
            <LinkButton
              type="button"
              color="slate"
              size="sm"
              disabled={busy}
              onClick={() => {
                setDraft(null);
                setError(null);
              }}
            >
              取消
            </LinkButton>
          </div>
        </form>
      ) : null}

      {pendingDelete ? (
        <DeleteThemeDialog
          theme={pendingDelete}
          taskCount={tasks.filter((task) => task.themeId === pendingDelete.id).length}
          busy={busy}
          error={error}
          onCancel={() => {
            if (busy) return;
            setPendingDelete(null);
            setError(null);
          }}
          onMove={async () => {
            setBusy(true);
            setError(null);
            try {
              await api.deleteTheme(pendingDelete.id, "move");
              setPendingDelete(null);
              onSelect(null);
              await onChanged();
            } catch (err) {
              setError(err instanceof Error ? err.message : "删除主题失败");
            } finally {
              setBusy(false);
            }
          }}
          onPurge={async () => {
            setBusy(true);
            setError(null);
            try {
              await api.deleteTheme(pendingDelete.id, "purge");
              setPendingDelete(null);
              onSelect(null);
              await onChanged();
            } catch (err) {
              setError(err instanceof Error ? err.message : "删除主题失败");
            } finally {
              setBusy(false);
            }
          }}
        />
      ) : null}
    </div>
  );
}

function DeleteThemeDialog({
  theme,
  taskCount,
  busy,
  error,
  onCancel,
  onMove,
  onPurge,
}: {
  theme: ThemeDto;
  taskCount: number;
  busy: boolean;
  error: string | null;
  onCancel: () => void;
  onMove: () => Promise<void>;
  onPurge: () => Promise<void>;
}) {
  return (
    <div className="theme-modal-backdrop" role="presentation" onClick={onCancel}>
      <div
        className="theme-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="theme-delete-title"
        onClick={(event) => event.stopPropagation()}
      >
        <h2 id="theme-delete-title">删除主题「{theme.name}」</h2>
        {taskCount > 0 ? (
          <p>该主题有 {taskCount} 个工作项，和工作项绑在一起。</p>
        ) : (
          <p>这个主题里没有工作项。</p>
        )}
        {error ? (
          <Alert status="error" variant="outline" size="sm" title={error} showClose={false} />
        ) : null}
        <div className="theme-modal-actions">
          {taskCount > 0 ? (
            <BezelButton
              type="button"
              color="slate"
              size="sm"
              label="挪回默认"
              disabled={busy}
              onClick={() => void onMove()}
            />
          ) : null}
          <BezelButton
            type="button"
            color="danger"
            size="sm"
            label={taskCount > 0 ? "一并删除" : "删除"}
            disabled={busy}
            onClick={() => void onPurge()}
          />
          <LinkButton type="button" color="slate" size="sm" disabled={busy} onClick={onCancel}>
            取消
          </LinkButton>
        </div>
      </div>
    </div>
  );
}

export function ThemeSectionHead({
  name,
  collapsed,
  onToggle,
}: {
  name: string;
  collapsed: boolean;
  onToggle: () => void;
}) {
  return (
    <button type="button" className="theme-section-head" onClick={onToggle}>
      <ChevronDown
        size={16}
        aria-hidden
        className={collapsed ? "is-collapsed" : undefined}
      />
      <span>{name}</span>
    </button>
  );
}
