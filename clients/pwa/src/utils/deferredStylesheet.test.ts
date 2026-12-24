import assert from "node:assert/strict";
import { it } from "node:test";
import { applyWhenLoaded } from "./deferredStylesheet";

const fakeLink = (sheet: CSSStyleSheet | null) =>
	Object.assign(new EventTarget(), { media: "print", sheet });

it("applies a stylesheet that has already arrived", () => {
	const link = fakeLink({} as CSSStyleSheet);
	applyWhenLoaded(link);
	assert.equal(link.media, "all");
});

it("waits for a stylesheet that is still loading", () => {
	const link = fakeLink(null);
	applyWhenLoaded(link);
	assert.equal(link.media, "print");
	link.dispatchEvent(new Event("load"));
	assert.equal(link.media, "all");
});
