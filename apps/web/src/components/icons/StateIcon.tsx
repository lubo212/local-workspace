import type { BoardColumnKey } from "@goosefs/types";

type Props = {
  columnKey: BoardColumnKey;
  size?: number;
  className?: string;
};

/** Plane 状态环观感复刻（自绘 SVG，无 propel） */
export function StateIcon({ columnKey, size = 14, className }: Props) {
  const common = {
    width: size,
    height: size,
    viewBox: "0 0 16 16",
    fill: "none",
    className,
    "aria-hidden": true as const,
  };

  switch (columnKey) {
    case "backlog":
      return (
        <svg {...common}>
          <circle
            cx="8"
            cy="8"
            r="5.5"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeDasharray="2.5 2"
          />
        </svg>
      );
    case "todo":
      return (
        <svg {...common}>
          <circle
            cx="8"
            cy="8"
            r="5.5"
            stroke="currentColor"
            strokeWidth="1.5"
          />
          <path
            d="M8 2.5v1.2M8 12.3v1.2M2.5 8h1.2M12.3 8h1.2"
            stroke="currentColor"
            strokeWidth="1.2"
            strokeLinecap="round"
          />
        </svg>
      );
    case "in_progress":
      return (
        <svg {...common}>
          <circle
            cx="8"
            cy="8"
            r="5.5"
            stroke="currentColor"
            strokeWidth="1.5"
            opacity="0.35"
          />
          <path
            d="M8 2.5a5.5 5.5 0 0 1 5.5 5.5"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
          />
        </svg>
      );
    case "done":
      return (
        <svg {...common}>
          <circle cx="8" cy="8" r="6" fill="currentColor" />
          <path
            d="M5.2 8.1 7.1 10l3.7-4.2"
            stroke="#fff"
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );
    case "cancelled":
      return (
        <svg {...common}>
          <circle
            cx="8"
            cy="8"
            r="5.5"
            stroke="currentColor"
            strokeWidth="1.5"
          />
          <path
            d="M5.5 5.5 10.5 10.5M10.5 5.5 5.5 10.5"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinecap="round"
          />
        </svg>
      );
  }
}
