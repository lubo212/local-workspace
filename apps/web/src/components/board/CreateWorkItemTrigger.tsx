import { Plus } from "lucide-react";
import { UI_COPY } from "@goosefs/types";

type Props = {
  onClick: () => void;
};

/** Non-draggable card-like row at column tail — opens create drawer. */
export function CreateWorkItemTrigger({ onClick }: Props) {
  return (
    <button
      type="button"
      className="create-work-item-card"
      onClick={onClick}
      data-no-dnd="true"
    >
      <Plus size={14} aria-hidden />
      <span>{UI_COPY.newWorkItem}</span>
    </button>
  );
}
