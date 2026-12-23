import { beforeEach, describe, expect, it, vi } from "vitest";

const destroyCallbacks: (() => void)[] = [];
vi.mock("svelte", () => ({
	onDestroy: (callback: () => void) => {
		destroyCallbacks.push(callback);
	},
}));

import { componentAsyncState } from "./componentAsyncState";

describe("componentAsyncState", () => {
	beforeEach(() => {
		destroyCallbacks.length = 0;
	});

	it("applies results while the component is alive", async () => {
		const loading = vi.fn();
		const apply = vi.fn();
		const request = componentAsyncState(loading);
		expect(await request.run(async () => "data", apply, vi.fn())).toBe(true);
		expect(apply.mock.calls).toEqual([["data"]]);
		expect(loading.mock.calls).toEqual([[true], [false]]);
	});

	it("discards pending results when the component is destroyed", async () => {
		const apply = vi.fn();
		const error = vi.fn();
		const request = componentAsyncState();
		let finish!: (value: string) => void;
		const pending = request.run(
			() =>
				new Promise<string>((resolve) => {
					finish = resolve;
				}),
			apply,
			error,
		);
		expect(destroyCallbacks).toHaveLength(1);
		for (const destroy of destroyCallbacks) destroy();
		finish("late data");
		expect(await pending).toBe(false);
		expect(apply).not.toHaveBeenCalled();
		expect(error).not.toHaveBeenCalled();
	});
});
