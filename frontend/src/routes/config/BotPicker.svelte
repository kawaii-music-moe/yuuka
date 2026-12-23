<script module lang="ts">
import type { BotView } from "$lib/api/types";

export interface BotPickerItem {
	id: string;
	name: string;
	avatarUrl?: string | null;
}

/** Bot 一覧（GET /api/bots）の 1 件を選択肢にする。 */
export function toBotPickerItem(bot: BotView): BotPickerItem {
	return {
		id: bot.id,
		name: bot.name || bot.id,
		avatarUrl: bot.discord_avatar_url,
	};
}
</script>

<script lang="ts">
// Bot の選択（PWA のエージェント選択 clients/pwa/src/components/AgentSelect.vue と同じ見た目）。
// アイコンと名前を並べたドロップダウン。切り替え先が 1 つなら表示だけ。
import { Icon } from "$lib/components/ui";

interface Props {
	bots: BotPickerItem[];
	value: string;
	/** 選び直したとき（同じ Bot を選んだときは呼ばない） */
	onchange?: (id: string) => void;
	/** 一覧のアクセシブル名 */
	label?: string;
	disabled?: boolean;
}
let {
	bots,
	value = $bindable(),
	onchange,
	label = "Bot を選ぶ",
	disabled = false,
}: Props = $props();

let open = $state(false);
let root = $state<HTMLElement>();
const current = $derived(bots.find((b) => b.id === value) ?? bots[0]);
const switchable = $derived(bots.length > 1 && !disabled);
// アイコン画像が読めなかった Bot（ロボットのアイコンに替える）。
let failed = $state<Record<string, boolean>>({});

function toggle() {
	if (switchable) open = !open;
}

function choose(id: string) {
	open = false;
	if (id === value) return;
	value = id;
	onchange?.(id);
}

function onPointerDown(event: PointerEvent) {
	if (open && root && !root.contains(event.target as Node)) open = false;
}
function onKeydown(event: KeyboardEvent) {
	if (event.key === "Escape" && open) {
		open = false;
		event.stopPropagation();
	}
}
</script>

<svelte:document onpointerdown={onPointerDown} />
<svelte:window onkeydown={onKeydown} />

{#snippet avatar(bot: BotPickerItem)}
	<span class="bot-picker-avatar">
		{#if bot.avatarUrl && !failed[bot.id]}
			<img
				src={bot.avatarUrl}
				alt=""
				loading="lazy"
				referrerpolicy="no-referrer"
				onerror={() => (failed = { ...failed, [bot.id]: true })}
			/>
		{:else}
			<Icon name="smart_toy" size={19} />
		{/if}
	</span>
{/snippet}

{#if current}
	<div class="bot-picker" bind:this={root}>
		<button
			type="button"
			class="bot-picker-current"
			disabled={!switchable}
			aria-haspopup="listbox"
			aria-expanded={open}
			aria-label={`${label}（選択中: ${current.name}）`}
			onclick={toggle}
		>
			{@render avatar(current)}
			<span class="bot-picker-name">{current.name}</span>
			{#if bots.length > 1}
				<span class="bot-picker-chevron" class:open><Icon name="expand_more" /></span>
			{/if}
		</button>
		{#if open}
			<ul class="bot-picker-options" role="listbox" aria-label={label}>
				{#each bots as bot (bot.id)}
					<li>
						<button
							type="button"
							role="option"
							class="bot-picker-option"
							class:selected={bot.id === current.id}
							aria-selected={bot.id === current.id}
							onclick={() => choose(bot.id)}
						>
							{@render avatar(bot)}
							<span class="bot-picker-name">{bot.name}</span>
						</button>
					</li>
				{/each}
			</ul>
		{/if}
	</div>
{/if}

<style>
	.bot-picker {
		position: relative;
		min-width: 0;
	}
	.bot-picker-current {
		display: flex;
		align-items: center;
		gap: 10px;
		width: 100%;
		padding: 6px 10px;
		border: 1px solid var(--border-matte);
		border-radius: 12px;
		background: var(--surface-2dp);
		color: var(--text-primary);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.bot-picker-current:hover:not(:disabled) {
		border-color: var(--color-primary);
	}
	.bot-picker-current:disabled {
		cursor: default;
	}
	.bot-picker-avatar {
		display: inline-grid;
		place-items: center;
		flex: none;
		width: 32px;
		height: 32px;
		overflow: hidden;
		border-radius: 50%;
		background: color-mix(in srgb, var(--color-primary) 18%, transparent);
		color: var(--color-primary);
	}
	.bot-picker-avatar img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.bot-picker-name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: 0.9rem;
		font-weight: 600;
	}
	.bot-picker-chevron {
		display: inline-flex;
		color: var(--text-secondary);
		transition: transform 0.15s ease;
	}
	.bot-picker-chevron.open {
		transform: rotate(180deg);
	}
	.bot-picker-options {
		position: absolute;
		top: 100%;
		left: 0;
		right: 0;
		z-index: 20;
		margin: 6px 0 0;
		padding: 6px;
		list-style: none;
		display: grid;
		gap: 2px;
		max-height: 320px;
		overflow-y: auto;
		border: 1px solid var(--border-matte);
		border-radius: 16px;
		background: var(--surface-2dp);
		box-shadow: 0 12px 32px rgba(0, 0, 0, 0.35);
	}
	.bot-picker-option {
		display: flex;
		align-items: center;
		gap: 10px;
		width: 100%;
		padding: 6px 10px 6px 6px;
		border: 0;
		border-radius: 999px;
		background: transparent;
		color: var(--text-primary);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.bot-picker-option:hover {
		background: var(--surface-4dp);
	}
	.bot-picker-option.selected {
		background: var(--color-primary);
		color: #1a1a1a;
	}
</style>
