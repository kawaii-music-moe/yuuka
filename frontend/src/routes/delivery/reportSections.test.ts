import { describe, expect, it } from "vitest";
import {
	describeSections,
	describeTarget,
	OTHER_SECTIONS,
	PRIVATE_SECTIONS,
	SECTION_ORDER,
	sectionFlags,
} from "./reportSections";

describe("section lists", () => {
	it("covers every section between the headed ones and the others", () => {
		expect(["weather", "news", ...OTHER_SECTIONS.map((s) => s.value)]).toEqual(
			SECTION_ORDER,
		);
		for (const section of PRIVATE_SECTIONS) {
			expect(SECTION_ORDER).toContain(section);
		}
	});
});

describe("sectionFlags", () => {
	it("starts with everything off", () => {
		const flags = sectionFlags();
		expect(Object.keys(flags)).toEqual(SECTION_ORDER);
		expect(Object.values(flags).every((on) => !on)).toBe(true);
	});

	it("turns on only the picked sections", () => {
		const flags = sectionFlags(["news", "finance"]);
		expect(SECTION_ORDER.filter((s) => flags[s])).toEqual(["news", "finance"]);
	});

	it("returns a new object each time", () => {
		expect(sectionFlags()).not.toBe(sectionFlags());
	});
});

describe("describeSections", () => {
	it("joins short names in the given order", () => {
		expect(describeSections(["weather", "schedules", "topics"])).toBe(
			"天気・予定・会話トピック",
		);
		expect(describeSections([])).toBe("");
	});
});

describe("describeTarget", () => {
	it("shows the channel only for reports without private sections", () => {
		expect(describeTarget({ target_type: "channel", private: false })).toBe(
			"チャンネル",
		);
		expect(describeTarget({ target_type: "channel", private: true })).toBe(
			"DM",
		);
		expect(describeTarget({ target_type: "dm", private: false })).toBe("DM");
	});
});
