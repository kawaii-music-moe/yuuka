<script lang="ts">
// 監査ログ全件モーダル（旧 modal-audit + fetchAdminAuditLogsModal + prev/next/filter）。
// action フィルタ + offset ページングを自前 state で持ち、開くたび / ページ・フィルタ変更で再取得。

import { untrack } from "svelte";
import { adminApi } from "$lib/api/services";
import type { AuditLogEntry } from "$lib/api/types";
import { componentAsyncState } from "$lib/componentAsyncState";
import { Button, Modal } from "$lib/components/ui";
import { toastError } from "$lib/stores/toast";
import AuditLogTable from "./AuditLogTable.svelte";

interface Props {
	open?: boolean;
}
let { open = $bindable(false) }: Props = $props();

const PAGE_SIZE = 20;
let page = $state(0);
let action = $state("");
let filterInput = $state("");
let logs = $state<AuditLogEntry[]>([]);
let total = $state(0);

const totalPages = $derived(Math.max(1, Math.ceil(total / PAGE_SIZE)));
const from = $derived(page * PAGE_SIZE + 1);
const to = $derived(page * PAGE_SIZE + logs.length);
const pageInfo = $derived(
	logs.length === 0
		? "0 件"
		: `${from}–${to} 件 / 全 ${total} 件（${page + 1} / ${totalPages} ページ）`,
);

// 開くたびに（現在のフィルタ入力を確定して）1ページ目から取得。
// 依存は open だけにする。load() は page / action を同期で読むため、そのままだと
// 「次へ」で page を変えるたびにこの effect が走り直して 1 ページ目へ戻ってしまう
// （フィルタ欄への入力でも再取得されてしまう）。
$effect(() => {
	if (!open) return;
	untrack(() => {
		action = filterInput.trim();
		page = 0;
		void load();
	});
});

const request = componentAsyncState();

async function load() {
	await request.run(
		() =>
			adminApi.auditLogs({
				limit: PAGE_SIZE,
				offset: page * PAGE_SIZE,
				action: action || undefined,
			}),
		(res) => {
			logs = res.logs ?? [];
			total = typeof res.total === "number" ? res.total : 0;
		},
		(e) => {
			toastError(e, "監査ログの取得に失敗しました");
			logs = [];
			total = 0;
		},
	);
}

function applyFilter(e: SubmitEvent) {
	e.preventDefault();
	action = filterInput.trim();
	page = 0;
	void load();
}
function prev() {
	if (page > 0) {
		page -= 1;
		void load();
	}
}
function next() {
	if (page + 1 < totalPages) {
		page += 1;
		void load();
	}
}
</script>

<Modal bind:open title="監査ログ（全件）" wide>
	<form class="audit-filter" onsubmit={applyFilter}>
		<input
			type="text"
			class="audit-filter-input"
			bind:value={filterInput}
			placeholder="action でフィルタ (空欄で全件)"
		/>
		<Button variant="secondary" type="submit">絞り込み</Button>
	</form>
	<AuditLogTable {logs} />
	<div class="audit-pager">
		<span class="description-text audit-page-info">{pageInfo}</span>
		<div class="audit-pager-btns">
			<Button variant="secondary" disabled={page === 0} onclick={prev}>前へ</Button>
			<Button variant="secondary" disabled={page + 1 >= totalPages || logs.length === 0} onclick={next}
				>次へ</Button
			>
		</div>
	</div>
</Modal>

<style>
	.audit-filter {
		display: flex;
		gap: 12px;
		margin-top: 8px;
		margin-bottom: 16px;
	}
	.audit-filter-input {
		flex-grow: 1;
		font-family: var(--font-family-mono);
	}
	.audit-pager {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		margin-top: 16px;
	}
	.audit-page-info {
		margin: 0;
	}
	.audit-pager-btns {
		display: flex;
		gap: 8px;
	}
</style>
