// 画面の出力に、圧縮したもの（`.br`・`.gz`）を並べて置く。サーバー（crates/yuuka-web/src/static_files.rs）は
// その場では圧縮せず、隣に圧縮したものがあれば、ブラウザが受け取れる形式で返す。
//
//   node scripts/precompress.mjs <Vite の assets フォルダー>
//
// PWA（clients/pwa の build）と管理画面（ルートの build:front）で使う。渡すのは assets だけにする。名前にハッシュが
// 付き、置いた後に中身が変わらないため（index.html は配信時に書き換わり、sw.js などは圧縮せずに返す）。

import { readdir, readFile, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";

/** これより小さいものは 1 回の通信に収まるので、圧縮しても速くならない。 */
const MIN_BYTES = 1024;
/** 最高の圧縮（11）では遅すぎる大きさ。25 MB の WASM は、11 だと 47 秒で 3.6 MB、9 だと 2 秒で 4.2 MB。 */
const LARGE_BYTES = 5 * 1024 * 1024;

const brotli = (data) =>
	brotliCompressSync(data, {
		params: {
			[constants.BROTLI_PARAM_QUALITY]: data.length > LARGE_BYTES ? 9 : 11,
			[constants.BROTLI_PARAM_SIZE_HINT]: data.length,
		},
	});
const gzip = (data) => gzipSync(data, { level: 9 });

const text = { ".br": brotli, ".gz": gzip };
/** 拡張子ごとに作るもの。画像やフォント（png・woff2 など）は圧縮済みなので入れない。 */
const FORMATS = {
	".js": text,
	".css": text,
	".svg": text,
	// 音声の WASM は WebGPU と一緒に使う。WebGPU が動く接続（https・localhost）では br が必ず通るので、gz は作らない。
	".wasm": { ".br": brotli },
};

/** `dir` の中を圧縮し、圧縮したファイルの数を返す。前に作ったものは消してから作り直す。 */
export async function precompress(dir) {
	const entries = await readdir(dir, { recursive: true, withFileTypes: true });
	const files = entries
		.filter((entry) => entry.isFile())
		.map((entry) => path.join(entry.parentPath, entry.name));
	// 元のファイルが変わったり無くなったりした後に残ると、前の版の中身を返してしまう。
	for (const file of files) if (/\.(br|gz)$/.test(file)) await rm(file);

	let count = 0;
	for (const file of files) {
		const formats = FORMATS[path.extname(file)];
		if (!formats) continue;
		const data = await readFile(file);
		if (data.length < MIN_BYTES) continue;
		for (const [suffix, compress] of Object.entries(formats))
			await writeFile(file + suffix, compress(data));
		count += 1;
	}
	return count;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
	const [dir] = process.argv.slice(2);
	if (!dir) throw new Error("Usage: node scripts/precompress.mjs <assets-dir>");
	console.log(`${dir}: ${await precompress(dir)} 件を圧縮しました`);
}
