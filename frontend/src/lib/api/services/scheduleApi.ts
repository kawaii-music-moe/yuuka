// scheduleApi — bot-scoped（scope:'bot'）。src/server/routes/scheduleRoutes.ts に対応。
import { api } from "../client";
import type { SchedulesResponse } from "../types";

const BOT = { scope: "bot" } as const;

export const scheduleApi = {
	/** GET /api/schedules?days=N — 直近 N 日間の予定一覧（既定7日） */
	list: (days = 7) =>
		api.get<SchedulesResponse>("/api/schedules", { ...BOT, query: { days } }),
};
