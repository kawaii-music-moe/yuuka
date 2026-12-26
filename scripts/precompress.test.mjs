import assert from "node:assert/strict";
import { mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { brotliDecompressSync, gunzipSync } from "node:zlib";
import { precompress } from "./precompress.mjs";

const script = "console.log('yuuka');\n".repeat(200);

/** `files` を置いたフォルダーを作る。テストが終わったら消す。 */
async function assets(t, files) {
	const dir = await mkdtemp(path.join(tmpdir(), "yuuka-precompress-"));
	t.after(() => rm(dir, { recursive: true, force: true }));
	for (const [name, content] of Object.entries(files))
		await writeFile(path.join(dir, name), content);
	return dir;
}

test("JS は br と gz、WASM は br だけを、同じ中身で並べる", async (t) => {
	const dir = await assets(t, {
		"index-BIDAdKj3.js": script,
		"ort-BJtBjfiH.wasm": script,
	});
	assert.equal(await precompress(dir), 2);
	assert.deepEqual((await readdir(dir)).sort(), [
		"index-BIDAdKj3.js",
		"index-BIDAdKj3.js.br",
		"index-BIDAdKj3.js.gz",
		"ort-BJtBjfiH.wasm",
		"ort-BJtBjfiH.wasm.br",
	]);
	const read = (name) => readFile(path.join(dir, name));
	const br = await read("index-BIDAdKj3.js.br");
	const gz = await read("index-BIDAdKj3.js.gz");
	assert.equal(brotliDecompressSync(br).toString(), script);
	assert.equal(gunzipSync(gz).toString(), script);
});

test("小さいものと圧縮済みの形式は飛ばす", async (t) => {
	const files = { "small-BIDAdKj3.js": "1", "photo-BIDAdKj3.png": script };
	const dir = await assets(t, files);
	assert.equal(await precompress(dir), 0);
	assert.deepEqual((await readdir(dir)).sort(), Object.keys(files).sort());
});

test("前の版の圧縮済みファイルを残さない", async (t) => {
	const dir = await assets(t, {
		"index-BIDAdKj3.js": script,
		"index-BIDAdKj3.js.br": "old",
		"small-BIDAdKj3.js": "1",
		"small-BIDAdKj3.js.gz": "old",
		"removed-BIDAdKj3.js.br": "old",
	});
	await precompress(dir);
	assert.deepEqual((await readdir(dir)).sort(), [
		"index-BIDAdKj3.js",
		"index-BIDAdKj3.js.br",
		"index-BIDAdKj3.js.gz",
		"small-BIDAdKj3.js",
	]);
	const br = await readFile(path.join(dir, "index-BIDAdKj3.js.br"));
	assert.equal(brotliDecompressSync(br).toString(), script);
});
