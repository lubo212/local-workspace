import { Calendar } from "lucide-react";
import { useRef } from "react";

type Props = {
  value: string;
  onChange: (next: string | null) => void;
  "aria-label"?: string;
};

/** Plane-like: clicking the whole control opens the native date picker. */
export function DateField({ value, onChange, "aria-label": ariaLabel }: Props) {
  const inputRef = useRef<HTMLInputElement>(null);

  const openPicker = () => {
    const el = inputRef.current;
    if (!el) return;
    try {
      el.showPicker();
    } catch {
      el.focus();
      el.click();
    }
  };

  return (
    <div
      className="date-field"
      role="button"
      tabIndex={0}
      aria-label={ariaLabel}
      onClick={openPicker}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          openPicker();
        }
      }}
    >
      <input
        ref={inputRef}
        type="date"
        className="date-field-input"
        value={value}
        onChange={(e) => onChange(e.target.value || null)}
        onClick={(e) => {
          e.stopPropagation();
          openPicker();
        }}
      />
      <Calendar size={14} className="date-field-icon" aria-hidden />
    </div>
  );
}
