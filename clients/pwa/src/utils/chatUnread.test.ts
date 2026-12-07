import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { ChatMessage } from "../api/contracts";
import { advanceReadId, firstUnreadMessage, messageSeq } from "./chatUnread";

const message = (id: string, role: ChatMessage["role"]): ChatMessage => ({
	id,
	role,
	content: "",
	createdAt: "2026-12-07T00:00:00Z",
});

describe("messageSeq", () => {
	it("reads saved ids as numbers", () => {
		assert.equal(messageSeq("42"), 42);
		assert.equal(messageSeq("local-1700000000000"), undefined);
		assert.equal(messageSeq(""), undefined);
	});
});

describe("firstUnreadMessage", () => {
	const today = [
		message("9", "user"),
		message("10", "agent"),
		message("11", "user"),
		message("12", "agent"),
		message("13", "agent"),
	];

	it("finds the first agent message after the last read one", () => {
		assert.equal(firstUnreadMessage(today, 10)?.id, "12");
	});

	it("compares ids as numbers, not strings", () => {
		assert.equal(firstUnreadMessage(today, 9)?.id, "10");
	});

	it("does not treat own messages as unread", () => {
		assert.equal(firstUnreadMessage([message("20", "user")], 10), undefined);
	});

	it("has no unread when everything is read", () => {
		assert.equal(firstUnreadMessage(today, 13), undefined);
	});

	it("treats yesterday's read position as before all of today's messages", () => {
		assert.equal(firstUnreadMessage(today, 3)?.id, "10");
	});

	it("shows the latest when nothing has been read on this device yet", () => {
		assert.equal(firstUnreadMessage(today, undefined), undefined);
	});

	it("ignores unsaved messages", () => {
		assert.equal(
			firstUnreadMessage([message("local-1", "agent")], 1),
			undefined,
		);
	});
});

describe("advanceReadId", () => {
	it("moves to the newest seen message", () => {
		assert.equal(advanceReadId(10, ["9", "12", "11"]), 12);
	});

	it("never moves back", () => {
		assert.equal(advanceReadId(20, ["12", "13"]), 20);
	});

	it("starts from the first seen message", () => {
		assert.equal(advanceReadId(undefined, ["5"]), 5);
		assert.equal(advanceReadId(undefined, []), undefined);
	});

	it("skips unsaved messages", () => {
		assert.equal(advanceReadId(3, ["local-99"]), 3);
	});
});
