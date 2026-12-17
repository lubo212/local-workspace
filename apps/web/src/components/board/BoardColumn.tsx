import { useDroppable } from "@dnd-kit/core";
import type {
  BoardColumnDto,
  BoardColumnKey,
  LabelDto,
  TaskDto,
} from "@goosefs/types";
import { StateIcon } from "../icons/StateIcon";
import { CreateWorkItemTrigger } from "./CreateWorkItemTrigger";
import { TaskCard } from "./TaskCard";

type Props = {
  column: BoardColumnDto;
  tasks: TaskDto[];
  columns: BoardColumnDto[];
  labelsById: Map<string, LabelDto>;
  childProgress: Map<string, { done: number; total: number }>;
  dropId: string;
  onCreateWorkItem: (columnId: string) => void;
  onOpenTask: (taskId: string) => void;
  onChangeStatus: (taskId: string, columnId: string) => void;
};

export function BoardColumnView({
  column,
  tasks,
  columns,
  labelsById,
  childProgress,
  dropId,
  onCreateWorkItem,
  onOpenTask,
  onChangeStatus,
}: Props) {
  const { setNodeRef, isOver } = useDroppable({ id: dropId });

  return (
    <section
      className={`board-column${isOver ? " is-over" : ""}`}
      aria-label={column.name}
    >
      <header className="board-column-header">
        <StateIcon columnKey={column.key as BoardColumnKey} size={14} />
        <span className="board-column-name">{column.name}</span>
        <span className="board-column-count">{tasks.length}</span>
      </header>
      <div ref={setNodeRef} className="board-column-body">
        {tasks.map((task) => (
          <TaskCard
            key={task.id}
            task={task}
            columnKey={column.key as BoardColumnKey}
            columns={columns}
            labelsById={labelsById}
            childProgress={childProgress.get(task.id)}
            onOpen={onOpenTask}
            onChangeStatus={onChangeStatus}
          />
        ))}
        <CreateWorkItemTrigger onClick={() => onCreateWorkItem(column.id)} />
      </div>
    </section>
  );
}
