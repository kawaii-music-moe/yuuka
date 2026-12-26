<script lang="ts">
// Playbook の実行履歴の一覧（表示だけ。取得とページの状態は BotPlaybooks が持つ）。
import type { PlaybookRunRecord } from "$lib/api/types";
import { Button, EmptyState, Icon } from "$lib/components/ui";
import {
	formatRunDuration,
	runStatusIcon,
	runStatusLabel,
} from "./playbookUtils";

interface Props {
	/** いまのページに出す分。 */
	runs: PlaybookRunRecord[];
	/** 0 始まりのページ番号。 */
	page: number;
	totalPages: number;
	onpage: (page: number) => void;
}

let { runs, page, totalPages, onpage }: Props = $props();
</script>

<div class="run-list">
	{#if runs.length > 0}
		{#each runs as run (run.id)}
			<div
				class="run-entry"
				class:failed={run.status === "failed"}
				class:success={run.status === "success"}
			>
				<div class="pb-run-head">
					<Icon name={runStatusIcon(run.status)} />
					<span class="pb-run-name">{run.playbook_name}</span>
					<span class="pb-run-status">{runStatusLabel(run.status)}</span>
				</div>
				<div class="pb-run-meta">
					{run.started_at}{#if formatRunDuration(run)}
						・所要 {formatRunDuration(run)}{/if}
				</div>
				{#if run.output}
					<pre class="pb-run-output">{run.output.slice(0, 300)}</pre>
				{/if}
			</div>
		{/each}
		{#if totalPages > 1}
			<div class="pb-pager">
				<Button
					variant="secondary"
					small
					disabled={page === 0}
					onclick={() => onpage(page - 1)}>前へ</Button
				>
				<span class="pb-pager-info">{page + 1} / {totalPages}</span>
				<Button
					variant="secondary"
					small
					disabled={page + 1 >= totalPages}
					onclick={() => onpage(page + 1)}>次へ</Button
				>
			</div>
		{/if}
	{:else}
		<EmptyState icon="history" message="実行履歴がありません。" />
	{/if}
</div>

<style>
	.pb-pager {
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 12px;
		margin-top: 8px;
	}
	.pb-pager-info {
		font-size: 0.85rem;
		color: var(--text-secondary);
	}
	.pb-run-head {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.pb-run-name {
		font-weight: 600;
		font-size: 0.85rem;
	}
	.pb-run-status {
		font-size: 0.72rem;
		color: var(--color-zinc-muted);
	}
	.pb-run-meta {
		font-size: 0.72rem;
		color: var(--color-zinc-muted);
		margin-top: 2px;
	}
	.pb-run-output {
		white-space: pre-wrap;
		word-break: break-word;
		max-height: 80px;
		overflow-y: auto;
		font-size: 0.72rem;
		margin: 6px 0 0;
		font-family: var(--font-family-mono);
		color: var(--color-zinc-muted);
	}
</style>
