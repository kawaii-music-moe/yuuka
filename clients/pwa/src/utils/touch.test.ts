import assert from "node:assert/strict";
import { it } from "node:test";
import { cameraCaptureAvailable } from "./camera";

const screen = (coarse: boolean) => ({
	matchMedia: (query: string) =>
		({ matches: coarse && query === "(pointer: coarse)" }) as MediaQueryList,
});

it("shows the camera button only on touch devices", () => {
	assert.equal(cameraCaptureAvailable(screen(true)), true);
	assert.equal(cameraCaptureAvailable(screen(false)), false);
});

it("hides the camera button outside the browser", () => {
	assert.equal(cameraCaptureAvailable(undefined), false);
});
