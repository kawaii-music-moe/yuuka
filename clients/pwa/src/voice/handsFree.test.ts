import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { handsFreeActive, nextHandsFree } from "./handsFree";

describe("nextHandsFree", () => {
	it("聞き取り → 送信 → 読み上げ → 聞き取り、を繰り返す", () => {
		let phase = nextHandsFree("idle", { type: "start" });
		assert.equal(phase, "listening");
		phase = nextHandsFree(phase, { type: "heard", text: "こんにちは" });
		assert.equal(phase, "sending");
		phase = nextHandsFree(phase, { type: "replied", speak: true });
		assert.equal(phase, "speaking");
		phase = nextHandsFree(phase, { type: "spoken" });
		assert.equal(phase, "listening");
	});
	it("読み上げが無ければ返事のあとすぐ聞き取る", () => {
		assert.equal(
			nextHandsFree("sending", { type: "replied", speak: false }),
			"listening",
		);
	});
	it("無音・停止・画面を離れた・エラーで止まる", () => {
		assert.equal(
			nextHandsFree("listening", { type: "heard", text: " " }),
			"stopped",
		);
		for (const type of ["stop", "leave", "error"] as const)
			for (const phase of ["listening", "sending", "speaking"] as const)
				assert.equal(nextHandsFree(phase, { type }), "stopped");
		assert.equal(nextHandsFree("idle", { type: "stop" }), "idle");
	});
	it("止まっているときは start 以外を無視する", () => {
		assert.equal(nextHandsFree("stopped", { type: "spoken" }), "stopped");
		assert.equal(nextHandsFree("stopped", { type: "start" }), "listening");
		assert.equal(handsFreeActive("speaking"), true);
		assert.equal(handsFreeActive("stopped"), false);
	});
});
