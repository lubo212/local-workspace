import { LayoutGrid, CalendarDays } from "lucide-react";
import { NavLink } from "react-router-dom";
import { UI_COPY } from "@goosefs/types";

type Props = {
  projectId: string;
};

export function ViewSwitch({ projectId }: Props) {
  const boardTo = `/projects/${projectId}/board`;
  const calendarTo = `/projects/${projectId}/calendar`;

  return (
    <div className="view-switch" role="tablist" aria-label="视图切换">
      <NavLink
        to={boardTo}
        className={({ isActive }) =>
          `view-switch-item${isActive ? " is-active" : ""}`
        }
        role="tab"
      >
        <LayoutGrid size={14} aria-hidden />
        {UI_COPY.board}
      </NavLink>
      <NavLink
        to={calendarTo}
        className={({ isActive }) =>
          `view-switch-item${isActive ? " is-active" : ""}`
        }
        role="tab"
      >
        <CalendarDays size={14} aria-hidden />
        {UI_COPY.calendar}
      </NavLink>
    </div>
  );
}
