import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("$lib/api/services", () => ({
	botAttributeApi: { guildOptions: vi.fn() },
}));

import { botAttributeApi } from "$lib/api/services";
import type { GuildOptionsResp } from "../config/configTypes";
import {
	clearGuildOptions,
	GUILD_OPTIONS_TTL_MS,
	loadGuildOptions,
} from "./guildOptionsCache";

const request = vi.mocked(botAttributeApi.guildOptions);
const available: GuildOptionsResp = { success: true, available: true };
const unavailable: GuildOptionsResp = { success: true, available: false };

describe("loadGuildOptions", () => {
	beforeEach(() => {
		vi.useFakeTimers();
		clearGuildOptions();
		request.mockReset();
		request.mockResolvedValue(available);
	});
	afterEach(() => vi.useRealTimers());

	it("shares one request between sections showing the same guild", async () => {
		await Promise.all([
			loadGuildOptions("bot", "guild"),
			loadGuildOptions("bot", "guild"),
		]);
		await loadGuildOptions("bot", "guild");
		expect(request).toHaveBeenCalledTimes(1);
		expect(request).toHaveBeenCalledWith("bot", { guildId: "guild" });
	});

	it("keeps bots and guilds apart", async () => {
		await loadGuildOptions("bot", "guild");
		await loadGuildOptions("bot", "other-guild");
		await loadGuildOptions("other-bot", "guild");
		expect(request).toHaveBeenCalledTimes(3);
	});

	it("fetches again after a refresh or when the entry expires", async () => {
		await loadGuildOptions("bot", "guild");
		clearGuildOptions();
		await loadGuildOptions("bot", "guild");
		expect(request).toHaveBeenCalledTimes(2);
		vi.advanceTimersByTime(GUILD_OPTIONS_TTL_MS);
		await loadGuildOptions("bot", "guild");
		expect(request).toHaveBeenCalledTimes(3);
	});

	it("does not keep failures or unavailable results", async () => {
		request.mockRejectedValueOnce(new Error("offline"));
		await expect(loadGuildOptions("bot", "guild")).rejects.toThrow("offline");
		request.mockResolvedValueOnce(unavailable);
		await loadGuildOptions("bot", "guild");
		await loadGuildOptions("bot", "guild");
		expect(request).toHaveBeenCalledTimes(3);
	});
});
