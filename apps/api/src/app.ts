import { createRoute, OpenAPIHono, z } from "@hono/zod-openapi";
import { Scalar } from "@scalar/hono-api-reference";
import { UI_COPY } from "@goosefs/types";

const ErrorSchema = z
  .object({
    error: z.object({
      code: z.string(),
      message: z.string(),
      details: z.unknown().optional(),
    }),
  })
  .openapi("ApiError");

const HealthSchema = z
  .object({
    status: z.string(),
    message: z.string(),
    product: z.string(),
  })
  .openapi("Health");

export function createApp() {
  const app = new OpenAPIHono();

  const healthRoute = createRoute({
    method: "get",
    path: "/api/v1/health",
    tags: ["系统"],
    summary: "健康检查",
    responses: {
      200: {
        description: "服务正常",
        content: {
          "application/json": {
            schema: HealthSchema,
          },
        },
      },
    },
  });

  app.openapi(healthRoute, (c) => {
    return c.json(
      {
        status: "ok",
        message: "服务正常",
        product: UI_COPY.productName,
      },
      200,
    );
  });

  const workspaceRoute = createRoute({
    method: "get",
    path: "/api/v1/workspace",
    tags: ["工作区"],
    summary: "获取默认工作区",
    responses: {
      501: {
        description: "Phase 0 占位",
        content: {
          "application/json": {
            schema: ErrorSchema,
          },
        },
      },
    },
  });

  app.openapi(workspaceRoute, (c) => {
    return c.json(
      {
        error: {
          code: "not_implemented",
          message: "工作区接口将在后续阶段实现",
        },
      },
      501,
    );
  });

  app.doc("/api/v1/openapi.json", {
    openapi: "3.1.0",
    info: {
      title: "个人工作台 API",
      version: "0.0.1",
      description: "goosefs 工作台 REST（Phase 0 空壳）",
    },
  });

  app.get(
    "/api/docs",
    Scalar({
      theme: "default",
      url: "/api/v1/openapi.json",
      pageTitle: "个人工作台 API",
    }),
  );

  return app;
}

export type App = ReturnType<typeof createApp>;
