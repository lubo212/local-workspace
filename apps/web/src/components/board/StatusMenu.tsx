import type { BoardColumnDto, BoardColumnKey } from "@goosefs/types";
import { StateIcon } from "../icons/StateIcon";

type Props = {
  columns: BoardColumnDto[];
  currentColumnId: string;
  onSelect: (columnId: string) => void;
  onClose: () => void;
};

export function StatusMenu({
  columns,
  currentColumnId,
  onSelect,
  onClose,
}: Props) {
  return (
    <div className="status-menu" role="menu">
      {columns.map((col) => (
        <button
          key={col.id}
          type="button"
          role="menuitem"
          className={`status-menu-item${col.id === currentColumnId ? " is-current" : ""}`}
          onClick={() => {
            onSelect(col.id);
            onClose();
          }}
        >
          <StateIcon columnKey={col.key as BoardColumnKey} size={14} />
          <span>{col.name}</span>
        </button>
      ))}
    </div>
  );
}
