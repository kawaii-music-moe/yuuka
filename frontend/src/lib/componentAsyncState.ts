import { onDestroy } from "svelte";
import { asyncState } from "./asyncState";

/**
 * コンポーネント用の asyncState。破棄時に、実行中の結果を自動で無効にする（cancel の書き忘れを防ぐ）。
 * onDestroy を使うため、コンポーネントの初期化中（<script> の直下）で呼ぶこと。
 */
export function componentAsyncState(onLoading?: (loading: boolean) => void) {
	const state = asyncState(onLoading);
	onDestroy(state.cancel);
	return state;
}
