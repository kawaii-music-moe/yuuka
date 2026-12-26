import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../client", () => ({
	api: { get: vi.fn(), post: vi.fn(), patch: vi.fn(), del: vi.fn() },
}));

import { api } from "../client";
import {
	floatToPcm16,
	fromBase64,
	pcm16ToFloat,
	speakBody,
	stateToBase64,
	toBase64,
	voiceApi,
} from "./voiceApi";

describe("bot voice endpoint contracts", () => {
	beforeEach(() => vi.clearAllMocks());

	it("passes the bot explicitly in the query and never injects it into the body", () => {
		const scope = { scope: "user", query: { botId: "bot_a" } };
		voiceApi.list("bot_a");
		expect(api.get).toHaveBeenCalledWith("/api/bots/voices", scope);

		const voice = {
			name: "ゆうか",
			caption: "",
			source: "design" as const,
			seconds: 0,
			speakerModel: "irodori-v4.1-small-mf",
			mask: [true],
			stateBase64: "AAAA",
			active: true,
		};
		voiceApi.create("bot_a", voice);
		expect(api.post).toHaveBeenCalledWith("/api/bots/voices", voice, scope);

		voiceApi.update("bot_a", "7", { active: true });
		expect(api.patch).toHaveBeenCalledWith(
			"/api/bots/voices/7",
			{ active: true },
			scope,
		);

		voiceApi.remove("bot_a", "7");
		expect(api.del).toHaveBeenCalledWith("/api/bots/voices/7", scope);
	});
});

describe("audio and speaker wire helpers", () => {
	it("round-trips base64", () => {
		const bytes = new Uint8Array([0, 1, 2, 250, 255]);
		expect(fromBase64(toBase64(bytes))).toEqual(bytes);
	});

	it("encodes speaker state as little-endian f32 bytes", () => {
		const state = new Float32Array([1, -0.5]);
		const bytes = fromBase64(stateToBase64(state));
		expect(bytes.length).toBe(8);
		const view = new DataView(bytes.buffer);
		expect(view.getFloat32(0, true)).toBe(1);
		expect(view.getFloat32(4, true)).toBe(-0.5);
	});

	it("converts between float audio and 16 bit PCM, clipping out-of-range samples", () => {
		const pcm = floatToPcm16(new Float32Array([0, 1, -1, 2]));
		const view = new DataView(pcm.buffer);
		expect(view.getInt16(0, true)).toBe(0);
		expect(view.getInt16(2, true)).toBe(0x7fff);
		expect(view.getInt16(4, true)).toBe(-0x7fff);
		expect(view.getInt16(6, true)).toBe(0x7fff);
		const back = pcm16ToFloat(new Uint8Array([...pcm, 9]));
		expect(back.length).toBe(4);
		expect(back[1]).toBeCloseTo(1, 3);
		expect(back[2]).toBeCloseTo(-1, 3);
	});

	it("builds the speak request for designed and saved voices", () => {
		expect(
			speakBody("こんにちは", {
				kind: "design",
				caption: "明るい",
				voiceSeed: 2,
			}),
		).toEqual({
			text: "こんにちは",
			voice: { kind: "design", caption: "明るい", voiceSeed: 2 },
			seed: 0,
			durationScale: 1,
		});
		const body = speakBody("こんにちは", {
			kind: "clone",
			caption: "",
			key: "bot-voice-7",
			speaker: { state: new Float32Array([1]), mask: [true] },
		});
		expect(body.voice).toEqual({
			kind: "clone",
			caption: "",
			key: "bot-voice-7",
			stateBase64: stateToBase64(new Float32Array([1])),
			mask: [true],
		});
	});
});
