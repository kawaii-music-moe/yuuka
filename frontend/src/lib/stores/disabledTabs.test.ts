import { get } from "svelte/store";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("$lib/api/services", () => ({
	botAttributeApi: { modules: vi.fn() },
}));

import { botAttributeApi } from "$lib/api/services";
import {
	disabledTabs,
	refreshDisabledTabs,
	syncDisabledTabs,
} from "./disabledTabs";

const request = vi.mocked(botAttributeApi.modules);

function disabled(tab: string) {
	return { success: true, modules: [{ settingsKey: tab, enabled: false }] };
}

describe("disabledTabs", () => {
	beforeEach(() => {
		request.mockReset();
	});

	it("applies the modules of the selected bot", async () => {
		request.mockResolvedValue(disabled("reminders"));
		await refreshDisabledTabs("bot-a");
		expect([...get(disabledTabs)]).toEqual(["reminders"]);

		syncDisabledTabs("bot-a", [{ settingsKey: "personal", enabled: false }]);
		expect([...get(disabledTabs)]).toEqual(["personal"]);
	});

	it("ignores late results of a bot that is no longer selected", async () => {
		let finish!: (value: ReturnType<typeof disabled>) => void;
		request.mockReturnValueOnce(
			new Promise((resolve) => {
				finish = resolve;
			}),
		);
		const older = refreshDisabledTabs("bot-a");
		request.mockResolvedValueOnce(disabled("personal"));
		await refreshDisabledTabs("bot-b");

		finish(disabled("reminders"));
		await older;
		syncDisabledTabs("bot-a", [{ settingsKey: "webhooks", enabled: false }]);
		expect([...get(disabledTabs)]).toEqual(["personal"]);
	});
});
