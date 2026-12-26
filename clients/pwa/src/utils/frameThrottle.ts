/** 次の描画フレームに処理を予約する関数（既定は requestAnimationFrame）。 */
export type FrameScheduler = {
	request: (callback: () => void) => number;
	cancel: (handle: number) => void;
};

const animationFrame: FrameScheduler = {
	request: (callback) => requestAnimationFrame(() => callback()),
	cancel: (handle) => cancelAnimationFrame(handle),
};

export type FrameThrottled = {
	(): void;
	/** 予約済みの呼び出しを取り消す（画面を離れるとき）。 */
	cancel(): void;
};

/**
 * `fn` の呼び出しを 1 フレームに 1 回へ間引く。スクロールのように 1 フレームに何度も届くイベントで、
 * レイアウトを読む処理を毎回走らせないために使う。予約中に何度呼んでも、次のフレームで 1 回だけ実行する。
 */
export function frameThrottle(
	fn: () => void,
	scheduler: FrameScheduler = animationFrame,
): FrameThrottled {
	let handle: number | undefined;
	const throttled = () => {
		if (handle !== undefined) return;
		handle = scheduler.request(() => {
			handle = undefined;
			fn();
		});
	};
	throttled.cancel = () => {
		if (handle === undefined) return;
		scheduler.cancel(handle);
		handle = undefined;
	};
	return throttled;
}
