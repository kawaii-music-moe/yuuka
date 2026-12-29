// `npm test`（tsx --test）で実行する。
import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
	archiveDayLabel,
	dayFromQuery,
	defaultArchiveDay,
	localDateTimeKey,
	WEEKDAYS,
} from "./format";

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

describe("日時の値", () => {
	it("datetime-local の値は月・日・時・分を 2 桁にそろえる", () => {
		assert.equal(
			localDateTimeKey(new Date(2026, 0, 2, 3, 4)),
			"2026-01-02T03:04",
		);
		assert.equal(
			localDateTimeKey(new Date(2026, 11, 31, 23, 59)),
			"2026-12-31T23:59",
		);
	});

	it("URL の日付は、実在する日だけを受け取る", () => {
		assert.deepEqual(dayFromQuery("2026-12-28"), new Date(2026, 11, 28));
		assert.equal(dayFromQuery("2026-02-30"), undefined);
		assert.equal(dayFromQuery("12/28"), undefined);
		assert.equal(dayFromQuery(undefined), undefined);
	});

	it("曜日は getDay の順に並ぶ", () => {
		assert.equal(WEEKDAYS[new Date(2026, 11, 2).getDay()], "水");
	});
});
