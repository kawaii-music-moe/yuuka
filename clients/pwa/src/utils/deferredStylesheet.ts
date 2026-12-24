/**
 * index.html で `media="print"` にした CSS を、届いてから画面に使う。印刷用の CSS は描画を止めないので、
 * 本文のフォントの CSS を待たずに画面を出せる（CSP がインラインの `onload` を許さないので、JS で切り替える）。
 */
export function applyWhenLoaded(
	link: Pick<HTMLLinkElement, "media" | "sheet" | "addEventListener">,
): void {
	const apply = () => {
		link.media = "all";
	};
	if (link.sheet) apply();
	else link.addEventListener("load", apply, { once: true });
}
