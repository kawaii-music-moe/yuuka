// メッセージを左へスワイプして返信する操作の判定（Discord・LINE と同じ向き）。描画と DOM は ChatMessageItem.vue。

/** 指を離したときに返信になる移動量（px）。 */
export const SWIPE_REPLY_PX = 56;
/** これだけ動くまでは、タップか縦スクロールかスワイプかを決めない（px）。 */
const SLOP_PX = 10;
/** 画面の端から始まる操作は、ブラウザの「戻る・進む」に譲る（px）。 */
const EDGE_PX = 20;
/** 返信になる位置を超えた分は、重くして止まりを伝える。 */
const RESISTANCE = 0.25;

export type SwipeStart = { x: number; y: number };

/** スワイプを始められる位置か（画面の左右の端は除く）。 */
export const canStartSwipe = (x: number, viewportWidth: number) =>
	x > EDGE_PX && x < viewportWidth - EDGE_PX;

/**
 * 押した位置と今の位置から、操作の種類を決める。まだ決められなければ undefined。
 * 左へ、縦より横に大きく動いたときだけスワイプにする。
 */
export function swipeIntent(
	start: SwipeStart,
	now: SwipeStart,
): "swipe" | "ignore" | undefined {
	const dx = now.x - start.x;
	const dy = now.y - start.y;
	if (Math.hypot(dx, dy) < SLOP_PX) return undefined;
	return dx < 0 && Math.abs(dx) > Math.abs(dy) * 1.5 ? "swipe" : "ignore";
}

/** メッセージを左へずらす量（px・0 以上）。返信になる位置から先は少しだけ動く。 */
export function swipeOffset(startX: number, nowX: number): number {
	const distance = Math.max(0, startX - nowX);
	if (distance <= SWIPE_REPLY_PX) return distance;
	return SWIPE_REPLY_PX + (distance - SWIPE_REPLY_PX) * RESISTANCE;
}
