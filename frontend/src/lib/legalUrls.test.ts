import { describe, expect, it } from "vitest";
import { contactHref, externalLegalUrl } from "./legalUrls";
import { withBasePath } from "./router";

const ORIGIN = "https://yuuka.example.com";

describe("externalLegalUrl", () => {
	it("uses the built-in page when unset or pointing at itself", () => {
		for (const url of [
			"",
			"  ",
			"/terms",
			"/terms/",
			withBasePath("/terms"),
			`${ORIGIN}/terms`,
			`${ORIGIN}${withBasePath("/terms")}?x=1`,
		])
			expect(externalLegalUrl(url, "/terms", ORIGIN)).toBeNull();
	});

	it("returns the operator's own page", () => {
		expect(
			externalLegalUrl("https://example.org/terms", "/terms", ORIGIN),
		).toBe("https://example.org/terms");
		expect(externalLegalUrl("/legal/terms.html", "/terms", ORIGIN)).toBe(
			`${ORIGIN}/legal/terms.html`,
		);
	});

	it("ignores schemes other than http(s)", () => {
		expect(
			externalLegalUrl("javascript:alert(1)", "/terms", ORIGIN),
		).toBeNull();
	});
});

describe("contactHref", () => {
	it("links URLs and mail addresses only", () => {
		expect(contactHref("https://example.org/contact")).toBe(
			"https://example.org/contact",
		);
		expect(contactHref("admin@example.org")).toBe("mailto:admin@example.org");
		expect(contactHref("Discord の example まで")).toBeNull();
		expect(contactHref("javascript:alert(1)")).toBeNull();
		expect(contactHref("")).toBeNull();
	});
});
