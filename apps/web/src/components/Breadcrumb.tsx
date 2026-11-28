import { Fragment } from "react";
import { Link } from "react-router-dom";

export type BreadcrumbItem = {
  label: string;
  to?: string;
};

type Props = {
  items: BreadcrumbItem[];
};

export function Breadcrumb({ items }: Props) {
  return (
    <nav className="breadcrumb" aria-label="面包屑">
      {items.map((item, index) => {
        const isLast = index === items.length - 1;
        return (
          <Fragment key={`${item.label}-${index}`}>
            {index > 0 ? (
              <span className="breadcrumb-sep" aria-hidden>
                /
              </span>
            ) : null}
            {item.to && !isLast ? (
              <Link className="breadcrumb-link" to={item.to}>
                {item.label}
              </Link>
            ) : (
              <span
                className={isLast ? "breadcrumb-current" : "breadcrumb-link"}
                aria-current={isLast ? "page" : undefined}
              >
                {item.label}
              </span>
            )}
          </Fragment>
        );
      })}
    </nav>
  );
}
