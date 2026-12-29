import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { ChatMessage } from "../api/contracts";
import { canReplyTo, quoteOf, quoteText } from "./chatQuote";

const message = (id: string, content: string): ChatMessage => ({
	id,
	role: "agent",
	content,
	createdAt: "2026-12-27T00:00:00Z",
});

describe("quoteText", () => {
	it("flattens markdown into one line", () => {
		assert.equal(
			quoteText(
				quoteOf(
					message("1", "## 予定\n\n- **歯医者** 14:00\n- [地図](https://x)"),
				),
			),
			"予定 歯医者 14:00 地図",
		);
	});

	it("shows an attachment label when there is no text", () => {
		assert.equal(quoteText(quoteOf(message("1", ""))), "[添付ファイル]");
	});
});

describe("quoteOf", () => {
	it("cuts long messages without splitting characters", () => {
		assert.equal(quoteOf(message("1", "😀".repeat(200))).content.length, 320);
	});
});

describe("canReplyTo", () => {
	it("accepts only messages the server has stored", () => {
		assert.equal(canReplyTo(message("12", "a")), true);
		assert.equal(canReplyTo(message("local-1", "a")), false);
	});
});
