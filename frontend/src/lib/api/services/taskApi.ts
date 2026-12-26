// taskApi — bot-scoped（scope:'bot'）。src/server/routes/todoRoutes.ts に対応。
import { api } from "../client";
import type { TasksResponse } from "../types";

const BOT = { scope: "bot" } as const;

export const taskApi = {
	/** GET /api/tasks — 親タスク＋サブタスク一覧（status/tag フィルタ可） */
	list: (query?: { status?: string; tag?: string }) =>
		api.get<TasksResponse>("/api/tasks", { ...BOT, query }),
};
