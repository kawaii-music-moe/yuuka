<script lang="ts" module>
export type TargetType = "dm" | "channel" | "device";
</script>

<script lang="ts">
// 送り先（DM / チャンネル / デバイス）を選ぶ枠つき入力。定期報告の報告先・Webhook の通知先・
// 時刻と通知の通知先で共用する。
// 枠の幅は固定。DM のときはプルダウンが枠いっぱいに広がり、チャンネル・デバイスにすると
// プルダウンが本来の幅へ縮んで、空いた右側にチャンネル ID の入力欄（デバイスなら端末の選択）が伸びてくる。
import { Select, type SelectOption } from "$lib/components/ui";

interface Props {
	/** プルダウン（トリガーボタン）の id。label の for に使う */
	id: string;
	/** チャンネル ID 入力欄（デバイスなら端末の選択）の id */
	idInputId: string;
	type: TargetType;
	targetId: string;
	/** `disabled` の選択肢は表示するが選べない */
	options?: { value: TargetType; label: string; disabled?: boolean }[];
	/** type が device のときに選べる端末（value は端末 ID） */
	devices?: SelectOption[];
	/** 選べる送り先が無いときなど、枠ごと操作できなくする */
	disabled?: boolean;
	/** disabled で、選べる選択肢が無いときにプルダウンへ出す文言 */
	placeholder?: string;
}
let {
	id,
	idInputId,
	type = $bindable(),
	targetId = $bindable(),
	options = [
		{ value: "dm", label: "DM" },
		{ value: "channel", label: "チャンネル" },
	],
	devices = [],
	disabled = false,
	placeholder = "",
}: Props = $props();

const open = $derived(
	!disabled && (type === "channel" || type === "device"),
);
</script>

<div class="joined-field" class:open class:disabled>
	<Select
		{id}
		class="target-select"
		{options}
		{placeholder}
		{disabled}
		bind:value={type}
	/>
	<div class="target-extra" inert={!open}>
		<span class="divider" aria-hidden="true"></span>
		{#if type === "device"}
			<Select
				id={idInputId}
				class="device-select"
				options={devices}
				placeholder="端末を選んでください"
				ariaLabel="通知を受け取る端末"
				bind:value={targetId}
			/>
		{:else}
			<input
				id={idInputId}
				type="text"
				autocomplete="off"
				placeholder="チャンネルID（例: 123456789012345678）"
				aria-label="チャンネルID"
				bind:value={targetId}
			/>
		{/if}
	</div>
</div>

<style>
	.joined-field :global(.target-select) {
		flex: 1 0 auto;
		transition: flex-grow 0.3s ease;
	}
	.joined-field.open :global(.target-select) {
		flex-grow: 0;
	}
	.joined-field.disabled {
		opacity: 0.5;
	}
	.target-extra {
		display: flex;
		flex: 1 1 0;
		width: 0;
		min-width: 0;
		overflow: hidden;
		flex-grow: 0;
		opacity: 0;
		transition:
			flex-grow 0.3s ease,
			opacity 0.2s ease;
	}
	.joined-field.open .target-extra {
		flex-grow: 1;
		opacity: 1;
	}
	.target-extra :global(.device-select) {
		flex: 1;
		min-width: 0;
	}
	/* 入力欄は Discord 設定ページと同じく枠線・フォーカスリングなし。 */
	.target-extra input,
	.target-extra input:focus {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: none;
		box-shadow: none;
		background: transparent;
	}
</style>
