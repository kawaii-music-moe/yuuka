import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { type FrameScheduler, frameThrottle } from "./frameThrottle";

/** 手で進めるフレーム。`flush()` で予約済みの処理を実行する。 */
function manualFrames() {
	let next = 1;
	const queued = new Map<number, () => void>();
	const scheduler: FrameScheduler = {
		request: (callback) => {
			const handle = next++;
			queued.set(handle, callback);
			return handle;
		},
		cancel: (handle) => {
			queued.delete(handle);
		},
	};
	const flush = () => {
		const callbacks = [...queued.values()];
		queued.clear();
		for (const callback of callbacks) callback();
	};
	return { scheduler, flush, pending: () => queued.size };
}

describe("frameThrottle", () => {
	it("runs once per frame however many times it is called", () => {
		const frames = manualFrames();
		let runs = 0;
		const throttled = frameThrottle(() => {
			runs++;
		}, frames.scheduler);
		throttled();
		throttled();
		throttled();
		assert.equal(runs, 0);
		assert.equal(frames.pending(), 1);
		frames.flush();
		assert.equal(runs, 1);
	});

	it("can be scheduled again after the frame ran", () => {
		const frames = manualFrames();
		let runs = 0;
		const throttled = frameThrottle(() => {
			runs++;
		}, frames.scheduler);
		throttled();
		frames.flush();
		throttled();
		frames.flush();
		assert.equal(runs, 2);
	});

	it("cancel drops the scheduled call", () => {
		const frames = manualFrames();
		let runs = 0;
		const throttled = frameThrottle(() => {
			runs++;
		}, frames.scheduler);
		throttled();
		throttled.cancel();
		frames.flush();
		assert.equal(runs, 0);
		throttled();
		frames.flush();
		assert.equal(runs, 1);
	});
});
