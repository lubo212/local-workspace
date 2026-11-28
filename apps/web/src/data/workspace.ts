/** Phase 1 演示数据：默认单一工作区 + 项目占位（无 API） */

import { UI_COPY } from "@goosefs/types";

export type DemoProject = {
  id: string;
  name: string;
  slug: string;
};

export const DEFAULT_WORKSPACE = {
  id: "ws-default",
  name: UI_COPY.defaultWorkspace,
} as const;

export const DEMO_PROJECTS: readonly DemoProject[] = [
  { id: "proj-alpha", name: "Alpha", slug: "alpha" },
  { id: "proj-beta", name: "Beta", slug: "beta" },
] as const;

export const DEFAULT_PROJECT_ID = DEMO_PROJECTS[0]!.id;

export function getProjectById(id: string): DemoProject | undefined {
  return DEMO_PROJECTS.find((p) => p.id === id);
}
