import { CalendarDays, LayoutGrid } from "lucide-react";
import { useLocation, useNavigate } from "react-router-dom";
import { ButtonGroup } from "@shadeui/ui";
import { UI_COPY } from "@goosefs/types";

type Props = {
  projectId: string;
};

export function ViewSwitch({ projectId }: Props) {
  const location = useLocation();
  const navigate = useNavigate();
  const value = location.pathname.endsWith("/calendar") ? "calendar" : "board";

  return (
    <ButtonGroup
      size="sm"
      aria-label="视图切换"
      value={value}
      onValueChange={(next) =>
        navigate({
          pathname: `/projects/${projectId}/${next}`,
          search: location.search,
        })
      }
      items={[
        {
          value: "board",
          label: UI_COPY.board,
          icon: <LayoutGrid size={14} aria-hidden />,
        },
        {
          value: "calendar",
          label: UI_COPY.calendar,
          icon: <CalendarDays size={14} aria-hidden />,
        },
      ]}
    />
  );
}
