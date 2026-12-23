<script lang="ts">
// 登録済みの定期報告の一覧（表示だけ。取得・編集・切り替え・削除は BotDelivery が行う）。
import type { PeriodicReport } from "$lib/api/types";
import { EmptyState, EntryActions } from "$lib/components/ui";
import { describeSections, describeTarget } from "./reportSections";

interface Props {
	reports: PeriodicReport[];
	/** 上のフォームで編集中の報告の ID。 */
	editingId: number | null;
	onedit: (report: PeriodicReport) => void;
	ontoggle: (report: PeriodicReport) => void;
	ondelete: (report: PeriodicReport) => void;
}

let { reports, editingId, onedit, ontoggle, ondelete }: Props = $props();
</script>

<div class="report-list">
	{#if reports.length > 0}
		{#each reports as r (r.id)}
			<div class="card-item glass report-item" class:editing={editingId === r.id}>
				<div class="report-item-body">
					<span class="report-name">{r.name}</span>
					<div class="report-meta">
						<span class="report-cron">{r.schedule_cron}</span>
						<span>{describeTarget(r)}</span>
						<span>{describeSections(r.sections)}</span>
					</div>
				</div>
				<EntryActions
					name={r.name}
					enabled={r.enabled}
					onedit={() => onedit(r)}
					ontoggle={() => ontoggle(r)}
					ondelete={() => ondelete(r)}
				/>
			</div>
		{/each}
	{:else}
		<EmptyState
			icon="summarize"
			message="定期報告はまだありません。上のフォームから登録できます。"
		/>
	{/if}
</div>

<style>
	/* 登録済みの一覧: [名前 + 概要] [編集] [有効/無効] [削除] */
	.report-list {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin-top: 16px;
	}
	.report-item {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		/* 共通 .card-item の左右 -12px をやめ、セクションの罫線より横に出ないようにする */
		margin: 0;
	}
	/* 一番下の項目はセクション（カード）の枠線と重なるので、下罫線を消す */
	.report-item:last-child {
		border-bottom: none;
	}
	.report-item.editing {
		outline: 1px solid var(--color-primary);
	}
	.report-item-body {
		flex: 1;
		min-width: 0;
	}
	.report-name {
		font-weight: 600;
	}
	.report-meta {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 12px;
		margin-top: 4px;
		font-size: 0.78rem;
		color: var(--color-zinc-muted);
	}
	.report-cron {
		font-family: var(--font-family-mono);
	}
</style>
