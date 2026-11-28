import type { ReactNode } from "react";
import { Breadcrumb, type BreadcrumbItem } from "../components/Breadcrumb";

type Props = {
  items: BreadcrumbItem[];
  trailing?: ReactNode;
};

export function MainHeader({ items, trailing }: Props) {
  return (
    <header className="main-header">
      <Breadcrumb items={items} />
      {trailing ? <div className="main-header-trailing">{trailing}</div> : null}
    </header>
  );
}
