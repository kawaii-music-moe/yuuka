<script lang="ts">
// 登録済みの一覧の行の右端に置く操作（編集・有効/無効・削除）。見た目は共通の .entry-actions / .btn-mini。
import Icon from "./Icon.svelte";

interface Props {
	/** 対象の名前（読み上げ用のラベルに使う）。 */
	name: string;
	enabled: boolean;
	/** 有効/無効の切り替えを押せないようにする。 */
	toggleDisabled?: boolean;
	onedit: () => void;
	ontoggle: () => void;
	ondelete: () => void;
}

let {
	name,
	enabled,
	toggleDisabled = false,
	onedit,
	ontoggle,
	ondelete,
}: Props = $props();
</script>

<div class="entry-actions">
	<button
		type="button"
		class="icon-plain"
		aria-label="「{name}」を編集"
		title="編集"
		onclick={onedit}
	>
		<Icon name="edit" />
	</button>
	<button
		type="button"
		class="btn-mini"
		class:is-on={enabled}
		aria-pressed={enabled}
		title={enabled ? "クリックで無効にする" : "クリックで有効にする"}
		disabled={toggleDisabled}
		onclick={ontoggle}
	>
		{enabled ? "有効" : "無効"}
	</button>
	<button
		type="button"
		class="icon-plain danger"
		aria-label="「{name}」を削除"
		title="削除"
		onclick={ondelete}
	>
		<Icon name="delete" />
	</button>
</div>
