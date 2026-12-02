import { describe, expect, it } from "vitest";
import { archiveDayLabel, defaultArchiveDay } from "./format";

describe("過去の会話の日付", () => {
	it("見出しは年月日と曜日", () => {
		expect(archiveDayLabel("2026-12-02")).toBe("2026年12月2日（水）");
	});

	it("最初に出すのは今日より前の最新の日", () => {
		const days = ["2026-12-03", "2026-12-01", "2026-11-28"];
		expect(defaultArchiveDay(days, "2026-12-03")).toBe("2026-12-01");
		expect(defaultArchiveDay(["2026-12-03"], "2026-12-03")).toBe("2026-12-03");
		expect(defaultArchiveDay([], "2026-12-03")).toBeUndefined();
	});
});
