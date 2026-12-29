import { onBeforeUnmount, onMounted, type Ref, ref } from "vue";

/**
 * 今の日時。画面を出している間は分が変わるたびに、ほかのタブやアプリから戻ったときもすぐに合わせる
 * （Android の `rememberCurrentMinute` と同じ）。隠れている間はブラウザがタイマーを間引くので、戻ったときに直す。
 */
export function useCurrentMinute(): Ref<Date> {
	const now = ref(new Date());
	let timer: ReturnType<typeof setTimeout> | undefined;
	function tick() {
		now.value = new Date();
		clearTimeout(timer);
		timer = setTimeout(tick, 60_000 - (now.value.getTime() % 60_000));
	}
	function handleVisibility() {
		if (document.visibilityState === "visible") tick();
	}
	onMounted(() => {
		tick();
		document.addEventListener("visibilitychange", handleVisibility);
	});
	onBeforeUnmount(() => {
		clearTimeout(timer);
		document.removeEventListener("visibilitychange", handleVisibility);
	});
	return now;
}
