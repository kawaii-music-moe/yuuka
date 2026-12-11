<script lang="ts">
// 監査ログの表。管理者画面の直近プレビューと全件モーダル（AuditModal）で共有する。

import type { AuditLogEntry } from "$lib/api/types";
import { maskDiscordId } from "./adminUtils";

interface Props {
	logs: AuditLogEntry[];
}
let { logs }: Props = $props();
</script>

<div class="table-responsive">
	<table class="expense-table audit-table">
		<thead>
			<tr>
				<th class="admin-table-th">日時</th>
				<th class="admin-table-th">ユーザー</th>
				<th class="admin-table-th">Action</th>
				<th class="admin-table-th">対象</th>
				<th class="admin-table-th">詳細</th>
			</tr>
		</thead>
		<tbody>
			{#if logs.length === 0}
				<tr><td colspan="5" class="audit-empty">監査ログはありません。</td></tr>
			{:else}
				{#each logs as log (log.id)}
					<tr>
						<td class="admin-table-td audit-date">{log.created_at}</td>
						<td class="admin-table-td admin-discord-id">{maskDiscordId(log.user_id)}</td>
						<td class="admin-table-td audit-action">{log.action}</td>
						<td class="admin-table-td audit-muted">{log.target || "—"}</td>
						<td class="admin-table-td audit-muted">{log.detail || "—"}</td>
					</tr>
				{/each}
			{/if}
		</tbody>
	</table>
</div>

<style>
	.audit-table {
		width: 100%;
	}
	.audit-empty {
		text-align: center;
		padding: 20px;
		color: var(--color-zinc-muted);
		font-size: 0.8rem;
	}
	.audit-date {
		font-size: 0.78rem;
		white-space: nowrap;
		color: var(--color-zinc-muted);
	}
	.audit-action {
		font-family: var(--font-family-mono);
		font-size: 0.78rem;
	}
	.audit-muted {
		font-size: 0.78rem;
		color: var(--color-zinc-muted);
	}
</style>
