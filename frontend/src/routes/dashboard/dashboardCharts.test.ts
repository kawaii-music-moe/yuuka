import { afterEach, describe, expect, it, vi } from "vitest";
import { priceTrendChart } from "./dashboardCharts";

const originalTimezone = process.env.TZ;
afterEach(() => {
	vi.useRealTimers();
	if (originalTimezone === undefined) delete process.env.TZ;
	else process.env.TZ = originalTimezone;
});

function expense(date: string, amount: number) {
	return { id: amount, amount, category: "食費", date };
}

describe("priceTrendChart", () => {
	// 1 つ目は日本時間の 11/11 8:30（UTC ではまだ 11/10）、2 つ目は西海岸の 12/31 18:00（UTC では翌年）。
	it.each([
		{
			timezone: "Asia/Tokyo",
			instant: "2026-11-10T23:30:00Z",
			today: "2026-11-11",
			yesterday: "2026-11-10",
			fiveDaysAgo: "2026-11-06",
			labels: ["5日前", "11/7", "11/8", "11/9", "昨日", "今日"],
		},
		{
			timezone: "America/Los_Angeles",
			instant: "2027-01-01T02:00:00Z",
			today: "2026-12-31",
			yesterday: "2026-12-30",
			fiveDaysAgo: "2026-12-26",
			labels: ["5日前", "12/27", "12/28", "12/29", "昨日", "今日"],
		},
	])("puts expenses on the local calendar day in $timezone", (c) => {
		process.env.TZ = c.timezone;
		vi.useFakeTimers();
		vi.setSystemTime(new Date(c.instant));

		const chart = priceTrendChart([
			expense(c.today, 1200),
			expense(c.today, 300),
			expense(c.yesterday, 700),
			expense(c.fiveDaysAgo, 50),
		]);

		expect(chart.points.map((p) => p.amount)).toEqual([50, 0, 0, 0, 700, 1500]);
		expect(chart.labels).toEqual(c.labels);
	});
});
