import assert from "node:assert/strict";
import { it } from "node:test";
import {
	planTimeRange,
	recordTime,
	timelineDayLabel,
	transitText,
} from "./timeline";

it("formats the day with its weekday", () => {
	assert.equal(timelineDayLabel("2026-12-03"), "12/3(木)");
});

it("joins plan times and transit routes, skipping missing parts", () => {
	assert.equal(planTimeRange("09:00", "10:00"), "09:00 〜 10:00");
	assert.equal(planTimeRange(null, "10:00"), "10:00");
	assert.equal(transitText("渋谷", "新宿", "山手線"), "渋谷 → 新宿（山手線）");
	assert.equal(transitText("渋谷", null, null), "渋谷");
});

it("takes HH:MM from recorded_at", () => {
	assert.equal(recordTime("2026-12-03 08:05:00"), "08:05");
	assert.equal(recordTime(null), "");
});
