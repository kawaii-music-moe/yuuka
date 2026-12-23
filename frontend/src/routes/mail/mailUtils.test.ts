import { describe, expect, it } from "vitest";
import {
	describeCondition,
	opOptions,
	setupBlocker,
	syncNotice,
} from "./mailUtils";

describe("opOptions", () => {
	it("offers the domain match only for addresses", () => {
		expect(opOptions("from").map((o) => o.value)).toContain("domain");
		expect(opOptions("subject").map((o) => o.value)).not.toContain("domain");
	});
});

describe("describeCondition", () => {
	it("reads as a sentence", () => {
		expect(
			describeCondition({ field: "from", op: "domain", value: "example.com" }),
		).toBe("差出人のドメインが「example.com」");
	});
});

describe("setupBlocker", () => {
	it("asks for the account first, then for the Gmail permission", () => {
		expect(setupBlocker({ account: null })).toBe("account");
		expect(
			setupBlocker({
				account: { email: "a@example.com", gmailGranted: false },
			}),
		).toBe("gmail");
		expect(
			setupBlocker({ account: { email: "a@example.com", gmailGranted: true } }),
		).toBeNull();
	});
});

describe("syncNotice", () => {
	const base = { lastSyncedAt: "2026-12-23 08:00:00", lastError: null };

	it("offers relinking only when the user has to act", () => {
		expect(syncNotice(null).relink).toBe(false);
		expect(syncNotice({ ...base, status: "active" })).toMatchObject({
			tone: "ok",
			relink: false,
		});
		expect(syncNotice({ ...base, status: "error" })).toMatchObject({
			tone: "warn",
			relink: false,
		});
		expect(syncNotice({ ...base, status: "needs_reauth" }).relink).toBe(true);
	});

	it("shows a missing permission even before the first sync", () => {
		const notice = syncNotice({
			status: "not_granted",
			lastSyncedAt: null,
			lastError: null,
		});
		expect(notice).toMatchObject({ tone: "warn", relink: true });
	});
});
