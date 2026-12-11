import type { ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { Breadcrumbs } from "@shadeui/ui";
import type { BreadcrumbItem } from "../components/Breadcrumb";

type Props = {
  items: BreadcrumbItem[];
  trailing?: ReactNode;
};

export function MainHeader({ items, trailing }: Props) {
  const navigate = useNavigate();

  return (
    <header className="main-header">
      <Breadcrumbs
        separator="slash"
        items={items.map((item, index) => {
          const current = index === items.length - 1;
          return {
            label: item.label,
            current,
            onClick:
              item.to && !current
                ? () => navigate(item.to as string)
                : undefined,
          };
        })}
      />
      {trailing ? <div className="main-header-trailing">{trailing}</div> : null}
    </header>
  );
}
