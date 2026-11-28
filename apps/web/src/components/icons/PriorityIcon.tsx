import {
  AlertCircle,
  Ban,
  SignalHigh,
  SignalLow,
  SignalMedium,
} from "lucide-react";
import type { TaskPriority } from "@goosefs/types";

type Props = {
  priority: TaskPriority;
  size?: number;
  className?: string;
};

export function PriorityIcon({ priority, size = 14, className }: Props) {
  const props = { size, className, "aria-hidden": true as const };
  switch (priority) {
    case "urgent":
      return <AlertCircle {...props} style={{ color: "var(--priority-urgent)" }} />;
    case "high":
      return <SignalHigh {...props} style={{ color: "var(--priority-high)" }} />;
    case "medium":
      return (
        <SignalMedium {...props} style={{ color: "var(--priority-medium)" }} />
      );
    case "low":
      return <SignalLow {...props} style={{ color: "var(--priority-low)" }} />;
    case "none":
    default:
      return <Ban {...props} style={{ color: "var(--priority-none)" }} />;
  }
}
