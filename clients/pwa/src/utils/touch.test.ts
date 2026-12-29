import assert from "node:assert/strict";
import { it } from "node:test";
import { isTouchPrimary } from "./touch";

const screen = (coarse: boolean) => ({
	matchMedia: (query: string) =>
		({ matches: coarse && query === "(pointer: coarse)" }) as MediaQueryList,
});

it("detects devices whose main input is touch", () => {
	assert.equal(isTouchPrimary(screen(true)), true);
	assert.equal(isTouchPrimary(screen(false)), false);
});

it("treats anything outside the browser as not touch", () => {
	assert.equal(isTouchPrimary(undefined), false);
});
