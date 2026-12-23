<script lang="ts">
// 管理者設定の一覧表の枠。見出し・空のときの文・右端の「操作」列をそろえる（行は呼び出し側が書く）。
import type { Snippet } from "svelte";

interface Props {
	/** 「操作」を除く列の見出し。 */
	headers: string[];
	/** 行が 1 つも無いか。 */
	empty: boolean;
	/** 行が無いときの文。 */
	emptyText: string;
	/** 「操作」列の幅。 */
	actionsWidth?: string;
	children: Snippet;
}

let {
	headers,
	empty,
	emptyText,
	actionsWidth = "160px",
	children,
}: Props = $props();
</script>

<div class="table-responsive">
	<table class="expense-table admin-table-full">
		<thead>
			<tr>
				{#each headers as header (header)}
					<th class="admin-table-th">{header}</th>
				{/each}
				<th class="admin-table-th admin-th-actions" style:width={actionsWidth}>操作</th>
			</tr>
		</thead>
		<tbody>
			{#if empty}
				<tr><td colspan={headers.length + 1} class="admin-empty">{emptyText}</td></tr>
			{:else}
				{@render children()}
			{/if}
		</tbody>
	</table>
</div>

<style>
	.admin-table-full {
		width: 100%;
	}
	.admin-th-actions {
		text-align: right;
	}
	.admin-empty {
		text-align: center;
		padding: 20px;
		color: var(--color-zinc-muted);
		font-size: 0.8rem;
	}
	/* 行は呼び出し側のマークアップなので :global で当てる */
	.admin-table-full :global(.admin-td-date) {
		font-size: 0.8rem;
		color: var(--color-zinc-muted);
	}
	.admin-table-full :global(.admin-td-actions) {
		text-align: right;
	}
</style>
