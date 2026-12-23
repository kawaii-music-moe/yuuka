// `npm test`（tsx --test）で実行する。
import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { detectPushSupport, toBase64Url } from "./push";

describe("detectPushSupport", () => {
	const iphone = {
		hasPush: false,
		userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)",
		maxTouchPoints: 5,
		standalone: false,
	};

	it("works wherever the browser has the Push API", () => {
		assert.equal(
			detectPushSupport({ ...iphone, hasPush: true, standalone: true }),
			"ok",
		);
	});

	it("asks iOS users to add the app to the home screen first", () => {
		assert.equal(detectPushSupport(iphone), "install");
		const ipad = { ...iphone, userAgent: "Mozilla/5.0 (Macintosh; Intel)" };
		assert.equal(detectPushSupport(ipad), "install");
	});

	it("does not suggest installing where it would not help", () => {
		assert.equal(
			detectPushSupport({ ...iphone, standalone: true }),
			"unsupported",
		);
		assert.equal(
			detectPushSupport({
				...iphone,
				userAgent: "Mozilla/5.0 (Macintosh; Intel)",
				maxTouchPoints: 0,
			}),
			"unsupported",
		);
	});
});

describe("toBase64Url", () => {
	it("matches the unpadded form the server uses", () => {
		assert.equal(
			toBase64Url(new Uint8Array([251, 255, 190, 1]).buffer),
			"-_--AQ",
		);
	});
});
