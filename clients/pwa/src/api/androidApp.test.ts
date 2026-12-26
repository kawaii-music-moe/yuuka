// `npm test`（tsx --test）で実行する。
import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { formatBytes, isAndroidAppInfo } from "./androidApp";

describe("isAndroidAppInfo", () => {
	it("accepts the version.json written by the exportApk Gradle task", () => {
		assert.ok(
			isAndroidAppInfo({ versionName: "0.1.0", versionCode: 2, size: 1964753 }),
		);
	});
	it("rejects malformed payloads", () => {
		for (const value of [
			null,
			"x",
			{},
			{ versionName: 1, versionCode: 2, size: 3 },
			{ versionName: "a", versionCode: "2", size: 3 },
		]) {
			assert.equal(isAndroidAppInfo(value), false, JSON.stringify(value));
		}
	});
});

describe("formatBytes", () => {
	it("formats KB and MB", () => {
		assert.equal(formatBytes(1964753), "1.9 MB");
		assert.equal(formatBytes(2048), "2 KB");
		assert.equal(formatBytes(10), "1 KB");
	});
});
