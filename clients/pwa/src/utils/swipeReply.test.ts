import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
	canStartSwipe,
	SWIPE_REPLY_PX,
	swipeIntent,
	swipeOffset,
} from "./swipeReply";

const start = { x: 200, y: 300 };

describe("swipeIntent", () => {
	it("waits until the finger has moved enough", () => {
		assert.equal(swipeIntent(start, { x: 195, y: 302 }), undefined);
	});

	it("is a swipe only when moving left, mostly horizontally", () => {
		assert.equal(swipeIntent(start, { x: 180, y: 304 }), "swipe");
		assert.equal(swipeIntent(start, { x: 220, y: 300 }), "ignore");
		assert.equal(swipeIntent(start, { x: 198, y: 330 }), "ignore");
		assert.equal(swipeIntent(start, { x: 188, y: 310 }), "ignore");
	});
});

describe("swipeOffset", () => {
	it("follows the finger, then resists past the reply position", () => {
		assert.equal(swipeOffset(200, 170), 30);
		assert.equal(swipeOffset(200, 230), 0);
		assert.equal(
			swipeOffset(200, 200 - SWIPE_REPLY_PX - 40),
			SWIPE_REPLY_PX + 10,
		);
	});
});

describe("canStartSwipe", () => {
	it("leaves the screen edges to the browser's back and forward gestures", () => {
		assert.equal(canStartSwipe(5, 390), false);
		assert.equal(canStartSwipe(385, 390), false);
		assert.equal(canStartSwipe(200, 390), true);
	});
});
