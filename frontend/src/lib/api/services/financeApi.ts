// financeApi — bot-scoped（scope:'bot'）。src/server/routes/financeRoutes.ts に対応。
import { api } from "../client";
import type { ExpensesResponse } from "../types";

const BOT = { scope: "bot" } as const;

export const financeApi = {
	/**
	 * GET /api/expenses — 収支一覧＋集計（total/incomeTotal/breakdown/trend）。
	 * 月フィルタは year/month（数値）。未指定ならサーバが当月を採用。
	 */
	list: (query?: { year?: number; month?: number }) =>
		api.get<ExpensesResponse>("/api/expenses", { ...BOT, query }),
};
