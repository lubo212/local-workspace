import { useState } from "react";
import { useSearchParams } from "react-router-dom";
import { ChevronDown, Plus, Trash2 } from "lucide-react";
import { Alert, BezelButton, DefaultInput, LinkButton } from "@shadeui/ui";
import type { TaskDto, ThemeDto } from "@goosefs/types";
import { api } from "../../api/client";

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
  const [creating, setCreating] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [pendingDelete, setPendingDelete] = useState<ThemeDto | null>(null);

  const submitCreate = async () => {
    const trimmed = name.trim();
    if (!trimmed) {
      setError("请填写主题名称");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const created = await api.createTheme(projectId, trimmed);
      setCreating(false);
      setName("");
      await onChanged();
      onSelect(created.id);
    } catch (err) {
      setError(err instanceof Error ? err.message : "创建主题失败");
    } finally {
      setBusy(false);
    }
  };

  const submitRename = async () => {
    if (!selected || selected.isDefault) return;
    const trimmed = name.trim();
    if (!trimmed) {
      setError("请填写主题名称");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.renameTheme(selected.id, trimmed);
      setRenaming(false);
      setName("");
      await onChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : "改名失败");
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
              onClick={() => onSelect(theme.isDefault ? null : theme.id)}
            >
              {theme.name}
            </button>
          );
        })}
        <button
          type="button"
          className="theme-add"
          onClick={() => {
            setCreating(true);
            setRenaming(false);
            setName("");
            setError(null);
          }}
        >
          <Plus size={14} aria-hidden />
          主题
        </button>
        {!onDefault && selected ? (
          <>
            <button
              type="button"
              className="theme-text-btn"
              onClick={() => {
                setRenaming(true);
                setCreating(false);
                setName(selected.name);
                setError(null);
              }}
            >
              改名
            </button>
            <button
              type="button"
              className="theme-text-btn is-danger"
              onClick={() => setPendingDelete(selected)}
            >
              <Trash2 size={14} aria-hidden />
              删除
            </button>
          </>
        ) : null}
      </div>

      {creating || renaming ? (
        <form
          className="theme-editor"
          onSubmit={(event) => {
            event.preventDefault();
            void (renaming ? submitRename() : submitCreate());
          }}
        >
          <DefaultInput
            size="sm"
            headerLabel={renaming ? "主题名称" : "新主题"}
            showHeaderLabel
            value={name}
            placeholder="主题名称"
            error={Boolean(error)}
            aria-invalid={Boolean(error)}
            disabled={busy}
            onChange={(event) => {
              setName(event.target.value);
              if (error) setError(null);
            }}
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
                setCreating(false);
                setRenaming(false);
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
