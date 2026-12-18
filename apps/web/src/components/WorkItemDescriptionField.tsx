import { useId, useState } from "react";

const fields = {
  project: {
    label: "项目描述",
    placeholder: "这个项目覆盖哪些工作？",
    decision: "任务属于哪个项目",
  },
  theme: {
    label: "主题描述",
    placeholder: "例如：负责客户现网的技术排查和运维变更",
    decision: "任务属于哪个主题",
  },
  label: {
    label: "标签描述",
    placeholder: "例如：用于客户会议、需求确认和进度同步",
    decision: "任务应贴哪个标签",
  },
} as const;

type Props = {
  kind: keyof typeof fields;
  value: string;
  onChange: (value: string) => void;
  required?: boolean;
  disabled?: boolean;
  autoFocus?: boolean;
};

export function WorkItemDescriptionField({
  kind,
  value,
  onChange,
  required = false,
  disabled,
  autoFocus,
}: Props) {
  const id = useId();
  const [invalid, setInvalid] = useState(false);
  const { label, placeholder, decision } = fields[kind];
  const hintId = `${id}-hint`;
  const errorId = `${id}-error`;
  const emptyError = "请填写描述";

  return (
    <div className="work-item-context-field is-full-width">
      <label htmlFor={id}>{label}{required ? "（必填）" : ""}</label>
      <textarea
        id={id}
        rows={kind === "project" ? 3 : 2}
        maxLength={2000}
        placeholder={placeholder}
        value={value}
        required={required}
        disabled={disabled}
        autoFocus={autoFocus}
        aria-invalid={invalid || undefined}
        aria-describedby={invalid ? `${errorId} ${hintId}` : hintId}
        onInvalid={(event) => {
          event.preventDefault();
          setInvalid(true);
          event.currentTarget.focus();
        }}
        onChange={(event) => {
          const input = event.currentTarget;
          const empty = required && !input.value.trim();
          input.setCustomValidity(empty ? emptyError : "");
          if (!empty) setInvalid(false);
          onChange(input.value);
        }}
      />
      {invalid ? <span id={errorId} className="work-item-context-error" role="alert">{emptyError}</span> : null}
      <span id={hintId} className="work-item-context-hint">
        当你让 AI 分派任务时，它会参考这段描述判断{decision}，并按智能体职责自动分派。
      </span>
    </div>
  );
}
