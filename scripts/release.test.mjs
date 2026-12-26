import assert from "node:assert/strict";
import test from "node:test";
import { changelogSection, checkTag, releaseChangelog } from "./release.mjs";

const changelog = `# 変更履歴

## 未リリース

### 新機能

- 新しいもの

## β2.0.0（2026-06-22）

- 前のもの
`;

test("版の節だけを取り出す", () => {
	assert.equal(
		changelogSection(changelog, "未リリース"),
		"### 新機能\n\n- 新しいもの",
	);
	assert.equal(changelogSection(changelog, "β2.0.0"), "- 前のもの");
	assert.equal(changelogSection(changelog, "β2.0"), null);
});

test("タグは版と一致し、変更履歴に節があるものだけ通す", () => {
	assert.doesNotThrow(() => checkTag("β2.0.0", "2.0.0", changelog));
	assert.throws(() => checkTag("β2.1.0", "2.0.0", changelog), /一致しません/);
	assert.throws(() => checkTag("v2.0.0", "2.0.0", changelog), /一致しません/);
	assert.throws(() => checkTag("β2.1.0", "2.1.0", changelog), /節が無い/);
});

test("未リリースの節を新しい版の節にする", () => {
	const released = releaseChangelog(changelog, "β2.1.0", "2026-12-24");
	assert.equal(
		changelogSection(released, "β2.1.0"),
		"### 新機能\n\n- 新しいもの",
	);
	assert.equal(changelogSection(released, "未リリース"), "");
	assert.match(released, /^## β2\.1\.0（2026-12-24）$/m);
	assert.throws(
		() => releaseChangelog(released, "β2.2.0", "2026-12-25"),
		/空です/,
	);
	assert.throws(
		() => releaseChangelog(changelog, "β2.0.0", "2026-12-25"),
		/既にあります/,
	);
});
