/**
 * 文字フォントの CSS を適用する。
 *
 * この CSS は約 490KB あり、HTML に stylesheet として書くと、読み終わるまで画面が出ない。
 * そのため HTML では preload で取り始めるだけにし（vite.config.ts の googleFontsPlugin）、
 * スクリプトから付ける（スクリプトで足した stylesheet は描画を止めない）。
 * `onload` 属性で切り替えるよくある書き方は、CSP（script-src 'self'）で動かない。
 * 届くまでは代わりの書体で表示される。
 */
export function applyTextFonts(): void {
	const preload = document.querySelector<HTMLLinkElement>("link#text-fonts");
	if (!preload) return;
	const sheet = document.createElement("link");
	sheet.rel = "stylesheet";
	sheet.href = preload.href;
	document.head.append(sheet);
}
