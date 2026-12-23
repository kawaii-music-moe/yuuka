// 配布物に含まれる第三者のソフトウェアと、そのライセンス本文の一覧を標準出力へ書く。
// 実行ファイルに入る Rust のクレートと、画面（管理画面・PWA）に入る npm パッケージが対象。
// scripts/package-release.sh から、依存をインストール済みの状態で呼ぶ。
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, realpathSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const LICENSE_FILE = /^(licen[cs]e|copying|copyright|notice|unlicense)/i;

function licenseTexts(dir) {
	return readdirSync(dir, { withFileTypes: true })
		.filter((entry) => entry.isFile() && LICENSE_FILE.test(entry.name))
		.map((entry) => readFileSync(path.join(dir, entry.name), "utf8").trim())
		.filter(Boolean);
}

/** `yuuka` の実行ファイルにリンクされるクレート（ビルド時・テスト時だけの依存は除く）。 */
function cratePackages() {
	const metadata = JSON.parse(
		execFileSync(
			"cargo",
			[
				"metadata",
				"--locked",
				"--format-version=1",
				"--filter-platform=x86_64-unknown-linux-gnu",
			],
			{ cwd: root, encoding: "utf8", maxBuffer: 1 << 28 },
		),
	);
	const packages = new Map(metadata.packages.map((pkg) => [pkg.id, pkg]));
	const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
	const start = metadata.packages.find(
		(pkg) => pkg.name === "yuuka-supervisor",
	);
	const seen = new Set([start.id]);
	for (const id of seen) {
		for (const dep of nodes.get(id).deps) {
			if (dep.dep_kinds.some(({ kind }) => kind === null)) seen.add(dep.pkg);
		}
	}
	return [...seen]
		.map((id) => packages.get(id))
		.filter((pkg) => pkg.source !== null)
		.map((pkg) => ({
			name: pkg.name,
			version: pkg.version,
			license: pkg.license ?? "",
			url: pkg.repository ?? `https://crates.io/crates/${pkg.name}`,
			texts: licenseTexts(path.dirname(pkg.manifest_path)),
		}));
}

/** `from` から見える node_modules のパッケージの場所。 */
function resolvePackage(from, name) {
	for (let dir = from; ; dir = path.dirname(dir)) {
		const candidate = path.join(dir, "node_modules", name);
		if (existsSync(path.join(candidate, "package.json"))) {
			return realpathSync(candidate);
		}
		if (dir === path.dirname(dir)) return null;
	}
}

/** `dir` の dependencies（と `extra`）から辿れる npm パッケージ。 */
function npmPackages(dir, extra = []) {
	const manifest = (at) =>
		JSON.parse(readFileSync(path.join(at, "package.json"), "utf8"));
	const seen = new Map();
	const visit = (from, name, optional) => {
		const at = resolvePackage(from, name);
		if (!at) {
			if (optional) return;
			throw new Error(`${name} が見つかりません（${from}）`);
		}
		if (seen.has(at)) return;
		const pkg = manifest(at);
		const repository = pkg.repository?.url ?? pkg.repository;
		seen.set(at, {
			name: pkg.name,
			version: pkg.version,
			license: pkg.license ?? "",
			url:
				typeof repository === "string"
					? repository
					: `https://www.npmjs.com/package/${pkg.name}`,
			texts: licenseTexts(at),
		});
		for (const dep of Object.keys(pkg.dependencies ?? {}))
			visit(at, dep, false);
		for (const dep of Object.keys(pkg.optionalDependencies ?? {}))
			visit(at, dep, true);
	};
	for (const name of [...Object.keys(manifest(dir).dependencies), ...extra])
		visit(dir, name, false);
	return [...seen.values()];
}

const packages = [
	...cratePackages(),
	// svelte は devDependencies にあるが、ランタイムが画面に入る。
	...npmPackages(root, ["svelte"]),
	...npmPackages(path.join(root, "clients", "pwa")),
];
const byKey = new Map(
	packages.map((pkg) => [`${pkg.name} ${pkg.version}`, pkg]),
);
const sorted = [...byKey].sort(([a], [b]) => (a < b ? -1 : 1));

const textUsers = new Map();
for (const [key, { texts }] of sorted) {
	for (const text of texts) {
		textUsers.set(text, [...(textUsers.get(text) ?? []), key]);
	}
}

const rule = "=".repeat(80);
console.log(
	"Yuuka の配布物に含まれる第三者のソフトウェア（Third-party software）\n",
);
for (const [key, { license, url }] of sorted) {
	console.log(`- ${key} — ${license || "(see below)"} — ${url}`);
}
for (const [text, users] of textUsers) {
	console.log(`\n${rule}\n${users.join(", ")}\n${rule}\n\n${text}`);
}
