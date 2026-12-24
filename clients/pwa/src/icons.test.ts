import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { it } from "node:test";
import {
	ICON_FONT_URL,
	ICON_NAMES,
	type IconName,
	insertIconFontUrl,
} from "./icons";

const SRC = new URL("./", import.meta.url);

it("keeps the icons sorted and unique", () => {
	assert.deepEqual([...ICON_NAMES], [...new Set(ICON_NAMES)].sort());
});

it("lists only icons the app uses", () => {
	const source = readdirSync(SRC, { encoding: "utf8", recursive: true })
		.filter((path) => /\.(vue|ts)$/.test(path) && !path.endsWith(".test.ts"))
		.filter((path) => path !== "icons.ts")
		.map((path) => readFileSync(new URL(path, SRC), "utf8"))
		.join("\n");
	const unused = ICON_NAMES.filter(
		(name) => !new RegExp(`["']${name}["']`).test(source),
	);
	assert.deepEqual(unused, []);
});

it("rejects icons outside the list at type-check time", () => {
	// @ts-expect-error 一覧に無い名前は型が合わない（AppIcon・UiButton の引数も同じ型）。
	const missing: IconName = "not_in_the_list";
	assert.ok(!ICON_NAMES.includes(missing));
});

it("loads the icon font from the list in index.html", () => {
	const html = readFileSync(new URL("../index.html", SRC), "utf8");
	assert.ok(insertIconFontUrl(html).includes(`href="${ICON_FONT_URL}"`));
	assert.throws(() => insertIconFontUrl("<html></html>"), /見つからない/);
});
