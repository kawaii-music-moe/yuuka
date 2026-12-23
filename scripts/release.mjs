// リリースの版と変更履歴を扱う（手順は CONTRIBUTING.md「リリース」）。
//
//   node scripts/release.mjs check                版の表記がそろっているか確かめ、版を出力する
//   node scripts/release.mjs check --tag β2.1.0   加えて、タグと版の一致と CHANGELOG.md の節を確かめる
//   node scripts/release.mjs notes β2.1.0         CHANGELOG.md のその版の節を出力する（リリースの本文）
//   node scripts/release.mjs set 2.1.0            版を書き換え、CHANGELOG.md の「未リリース」をその版の節にする
//
// 版はリポジトリ全体で 1 つ。タグは `β<版>`、Cargo や npm には `<版>` を書く。
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const TAG_PREFIX = "β";
const CHANGELOG = "CHANGELOG.md";
const UNRELEASED = "未リリース";

// 版を書いているファイルと場所。1 つ目のかっこが版の前、2 つ目が版。
const VERSION_SITES = [
	["package.json", /^(\t"version": ")([^"]+)/gm],
	["Cargo.toml", /^(\[workspace\.package\]\nversion = ")([^"]+)/gm],
	["Cargo.lock", /^(name = "(?:yuuka-[a-z-]+|xtask)"\nversion = ")([^"]+)/gm],
	["clients/pwa/package.json", /^(\t"version": ")([^"]+)/gm],
	[
		"clients/pwa/package-lock.json",
		/("name": "agent-control-pwa",\n\s+"version": ")([^"]+)/g,
	],
	[
		"clients/desktop/Cargo.toml",
		/^(name = "yuuka-desktop"\nversion = ")([^"]+)/gm,
	],
	[
		"clients/desktop/Cargo.lock",
		/^(name = "yuuka-desktop"\nversion = ")([^"]+)/gm,
	],
	["clients/android/app/build.gradle.kts", /^(\s+versionName = ")([^"]+)/gm],
	["clients/android/wear/build.gradle.kts", /^(\s+versionName = ")([^"]+)/gm],
];

/** 全ファイルの版を読み、そろっていればその版を返す。 */
export function readVersion(root) {
	const found = [];
	for (const [file, pattern] of VERSION_SITES) {
		const text = readFileSync(path.join(root, file), "utf8");
		const versions = new Set(
			Array.from(text.matchAll(pattern), (match) => match[2]),
		);
		if (versions.size === 0) throw new Error(`${file} に版が見つかりません`);
		for (const version of versions) found.push({ file, version });
	}
	if (new Set(found.map(({ version }) => version)).size > 1) {
		const lines = found.map(({ file, version }) => `  ${version}  ${file}`);
		throw new Error(`版がそろっていません:\n${lines.join("\n")}`);
	}
	return found[0].version;
}

/** CHANGELOG の `## <見出し>` の節の本文。見出しの後ろの「（日付）」は無視する。無ければ null。 */
export function changelogSection(changelog, heading) {
	const lines = changelog.split("\n");
	const start = lines.findIndex(
		(line) =>
			line.startsWith("## ") && line.slice(3).split("（")[0].trim() === heading,
	);
	if (start < 0) return null;
	const length = lines
		.slice(start + 1)
		.findIndex((line) => line.startsWith("## "));
	const end = length < 0 ? lines.length : start + 1 + length;
	return lines
		.slice(start + 1, end)
		.join("\n")
		.trim();
}

/** タグが版と一致し、変更履歴が書かれていることを確かめる。 */
export function checkTag(tag, version, changelog) {
	if (tag !== `${TAG_PREFIX}${version}`) {
		throw new Error(
			`タグ ${tag} が版と一致しません（期待: ${TAG_PREFIX}${version}）`,
		);
	}
	if (!changelogSection(changelog, tag)) {
		throw new Error(`${CHANGELOG} に ${tag} の節が無いか、空です`);
	}
}

/** 「未リリース」の節を `tag` の節にし、空の「未リリース」を上に作る。 */
export function releaseChangelog(changelog, tag, date) {
	if (changelogSection(changelog, tag) !== null) {
		throw new Error(`${CHANGELOG} に ${tag} の節が既にあります`);
	}
	if (!changelogSection(changelog, UNRELEASED)) {
		throw new Error(`${CHANGELOG} の「${UNRELEASED}」が無いか、空です`);
	}
	return changelog.replace(
		`## ${UNRELEASED}\n`,
		`## ${UNRELEASED}\n\n## ${tag}（${date}）\n`,
	);
}

function setVersion(root, version) {
	if (!/^\d+\.\d+\.\d+$/.test(version)) {
		throw new Error(`版は 2.1.0 の形で指定してください: ${version}`);
	}
	const now = new Date();
	const date = [now.getFullYear(), now.getMonth() + 1, now.getDate()]
		.map((part) => String(part).padStart(2, "0"))
		.join("-");
	const changelogPath = path.join(root, CHANGELOG);
	const changelog = releaseChangelog(
		readFileSync(changelogPath, "utf8"),
		`${TAG_PREFIX}${version}`,
		date,
	);
	for (const [file, pattern] of VERSION_SITES) {
		const target = path.join(root, file);
		const text = readFileSync(target, "utf8");
		writeFileSync(
			target,
			text.replace(pattern, (_match, before) => `${before}${version}`),
		);
	}
	writeFileSync(changelogPath, changelog);
	return readVersion(root);
}

function main([command, ...args]) {
	const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
	const changelog = () => readFileSync(path.join(root, CHANGELOG), "utf8");
	if (command === "check" && args.length === 0) {
		return readVersion(root);
	}
	if (command === "check" && args[0] === "--tag" && args.length === 2) {
		const version = readVersion(root);
		checkTag(args[1], version, changelog());
		return version;
	}
	if (command === "notes" && args.length === 1) {
		const section = changelogSection(changelog(), args[0]);
		if (!section)
			throw new Error(`${CHANGELOG} に ${args[0]} の節がありません`);
		return section;
	}
	if (command === "set" && args.length === 1) return setVersion(root, args[0]);
	throw new Error(
		"Usage: node scripts/release.mjs check [--tag <tag>] | notes <tag> | set <version>",
	);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
	try {
		console.log(main(process.argv.slice(2)));
	} catch (error) {
		console.error(error.message);
		process.exitCode = 1;
	}
}
