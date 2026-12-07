import assert from "node:assert/strict";
import { test } from "node:test";
import { isReplyAfter } from "./chatPolling";
import type { ChatMessage } from "./contracts";

const msg = (
	id: string,
	role: ChatMessage["role"],
	notification?: boolean,
): ChatMessage => ({
	id,
	role,
	content: `c${id}`,
	createdAt: "2026-01-01T00:00:00Z",
	notification,
});

test("isReplyAfter: sinceId より後のエージェントの発言だけを返信とみなす", () => {
	assert.equal(isReplyAfter(msg("10", "agent"), "9"), true);
	assert.equal(isReplyAfter(msg("9", "agent"), "10"), false);
	assert.equal(isReplyAfter(msg("11", "user"), "10"), false);
});

test("isReplyAfter: お知らせは返信ではない", () => {
	assert.equal(isReplyAfter(msg("11", "agent", true), "10"), false);
});
