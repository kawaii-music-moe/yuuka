// コードブロックのハイライト（highlight.js・36 言語で約 300 KB）は、言語付きのコードブロックが
// 出てきたときに初めて読み込む（#331）。最初の画面で毎回読むと初回表示の JS が約 1.5 倍になっていた。
// 読み込んだ highlight.js は全画面で共有し、読み込みが終わると参照しているコンポーネントが描き直す。
import type { HLJSApi } from "highlight.js";
import { shallowRef } from "vue";

const loaded = shallowRef<HLJSApi>();
let loading: Promise<void> | undefined;

/** highlight.js の読み込みを（まだなら）始める。失敗したら次に呼ばれたとき読み直す。 */
export function loadHighlighter(): Promise<void> {
	loading ??= import("highlight.js/lib/common").then(
		(module) => {
			loaded.value = module.default;
		},
		() => {
			loading = undefined;
		},
	);
	return loading;
}

/**
 * 読み込み済みの highlight.js（まだなら読み込みを始めて undefined）。リアクティブなので、computed の中で
 * 呼べば読み込み後に描き直される。
 */
export function currentHighlighter(): HLJSApi | undefined {
	const hljs = loaded.value;
	if (!hljs) void loadHighlighter();
	return hljs;
}
