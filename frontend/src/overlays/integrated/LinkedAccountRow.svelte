<script lang="ts">
// 連携中の外部アカウント 1 件（Discord / Google 共通）。
//   { アイコン } { 表示名 }
//   {          } { ID または メールアドレス }
// 表示名が取れていない古い連携では、ID / メールを主表示にする。アイコンが無ければ頭文字を出す。
import type { Snippet } from "svelte";

interface Props {
	/** 表示名（未取得なら null） */
	name: string | null;
	/** ID またはメールアドレス */
	sub: string;
	/** アイコン URL（未取得なら null） */
	avatarUrl: string | null;
	/** 右側の操作ボタン */
	actions?: Snippet;
	/** 表示名の横に添える情報（primary など） */
	extra?: Snippet;
}

let { name, sub, avatarUrl, actions, extra }: Props = $props();

let broken = $state(false);
const title = $derived(name || sub);
const initial = $derived((title.trim()[0] ?? "?").toUpperCase());
</script>

<div class="glass linked-account">
	<div class="linked-account-avatar" aria-hidden="true">
		{#if avatarUrl && !broken}
			<img
				src={avatarUrl}
				alt=""
				referrerpolicy="no-referrer"
				onerror={() => (broken = true)}
			/>
		{:else}
			<span>{initial}</span>
		{/if}
	</div>
	<div class="linked-account-text">
		<div class="linked-account-name">
			<strong>{title}</strong>
			{@render extra?.()}
		</div>
		{#if name}
			<div class="linked-account-sub">{sub}</div>
		{/if}
	</div>
	{#if actions}
		<div class="linked-account-actions">{@render actions()}</div>
	{/if}
</div>

<style>
	.linked-account {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 12px 14px;
		border-radius: 8px;
	}
	.linked-account-avatar {
		width: 40px;
		height: 40px;
		flex-shrink: 0;
		border-radius: 50%;
		overflow: hidden;
		display: flex;
		align-items: center;
		justify-content: center;
		background: var(--color-zinc-800, #27272a);
		color: var(--color-zinc-muted, #a1a1aa);
		font-weight: 600;
	}
	.linked-account-avatar img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.linked-account-text {
		min-width: 0;
		flex: 1;
	}
	.linked-account-name {
		display: flex;
		align-items: baseline;
		gap: 6px;
		min-width: 0;
	}
	.linked-account-name strong {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.linked-account-sub {
		font-size: 0.78rem;
		color: var(--color-zinc-muted, #a1a1aa);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.linked-account-actions {
		display: flex;
		gap: 6px;
		flex-shrink: 0;
		flex-wrap: wrap;
		justify-content: flex-end;
	}
</style>
