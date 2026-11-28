import { useEffect, useState } from "react";
import type { ProjectDto } from "@goosefs/types";
import { api } from "../api/client";

export function useProjects() {
  const [projects, setProjects] = useState<ProjectDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const reload = async () => {
    setLoading(true);
    setError(null);
    try {
      setProjects(await api.projects());
    } catch (err) {
      setError(err instanceof Error ? err.message : "加载项目失败");
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void reload();
  }, []);

  return { projects, loading, error, reload };
}
