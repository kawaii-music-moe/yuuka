// `npm test`（tsx --test）で実行する。
import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { toBase64 } from "./base64";

describe("toBase64", () => {
	it("encodes bytes with padding", () => {
		assert.equal(toBase64(new Uint8Array([251, 255, 190, 1])), "+/++AQ==");
		assert.equal(toBase64(new Uint8Array(0)), "");
	});

	it("joins the chunks of a long input", () => {
		const bytes = Uint8Array.from(
			{ length: 0x8000 * 2 + 5 },
			(_, i) => i % 251,
		);
		assert.equal(toBase64(bytes), Buffer.from(bytes).toString("base64"));
	});

	it("encodes only the viewed part of the buffer", () => {
		const { buffer } = new Uint8Array([9, 1, 2, 3, 9]);
		assert.equal(toBase64(new Uint8Array(buffer, 1, 3)), "AQID");
	});
});
