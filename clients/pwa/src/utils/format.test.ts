// `npm test`（tsx --test）で実行する。
import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { archiveDayLabel, defaultArchiveDay } from "./format";

describe("過去の会話の日付", () => {
	it("見出しは年月日と曜日", () => {
		assert.equal(archiveDayLabel("2026-12-02"), "2026年12月2日（水）");
	});

	it("最初に出すのは今日より前の最新の日", () => {
		const days = ["2026-12-03", "2026-12-01", "2026-11-28"];
		assert.equal(defaultArchiveDay(days, "2026-12-03"), "2026-12-01");
		assert.equal(defaultArchiveDay(["2026-12-03"], "2026-12-03"), "2026-12-03");
		assert.equal(defaultArchiveDay([], "2026-12-03"), undefined);
	});
});
