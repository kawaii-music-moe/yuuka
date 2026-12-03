import { describe, expect, it } from "vitest";
import { googleEnabled, googleGrantBody } from "./googleAssign";

describe("googleEnabled", () => {
	it("連携なし（none）だけを未使用とみなす", () => {
		expect(googleEnabled({ google_setting: "primary" })).toBe(true);
		expect(googleEnabled({ google_setting: 12 })).toBe(true);
		expect(googleEnabled({ google_setting: "none" })).toBe(false);
	});
});

describe("googleGrantBody", () => {
	it("使うなら primary、使わないなら none にする", () => {
		expect(googleGrantBody("b1", true)).toEqual({
			botId: "b1",
			mode: "primary",
		});
		expect(googleGrantBody("b1", false)).toEqual({ botId: "b1", mode: "none" });
	});

	it("googleEnabled と往復できる", () => {
		for (const enabled of [true, false]) {
			const body = googleGrantBody("b", enabled);
			expect(googleEnabled({ google_setting: body.mode })).toBe(enabled);
		}
	});
});
