import { describe, expect, it } from "vitest";
import { parseCommaList } from "./commaList";

describe("parseCommaList", () => {
	it("splits on commas and trims each item", () => {
		expect(parseCommaList("AI, 天文 ,ゲーム")).toEqual([
			"AI",
			"天文",
			"ゲーム",
		]);
	});

	it("drops empty items", () => {
		expect(parseCommaList("")).toEqual([]);
		expect(parseCommaList(" , ,")).toEqual([]);
		expect(parseCommaList("売上,,集計,")).toEqual(["売上", "集計"]);
	});

	it("keeps the order, duplicates and spaces inside an item", () => {
		expect(parseCommaList("b, a b, b")).toEqual(["b", "a b", "b"]);
	});
});
