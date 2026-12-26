<script lang="ts">
// 利用申請（承認待ち）（旧 renderAssistantRequests + decideMemberRequest）。

import { botAttributeApi } from "$lib/api/services";
import { componentAsyncState } from "$lib/componentAsyncState";
import { pushToast, toastError } from "$lib/stores/toast";
import type { MemberRequest, MemberRequestsResp } from "../config/configTypes";
import AddButton from "./AddButton.svelte";
import DeleteButton from "./DeleteButton.svelte";

interface Props {
	botId: string;
	/** リロード同期用（親が assistant-config を引き直すたび ++ される nonce） */
	reloadKey: number;
	/** 承認/却下後に親の設定全体を再取得させる */
	onchanged: () => void;
}
let { botId, reloadKey, onchanged }: Props = $props();

let requests = $state<MemberRequest[]>([]);
let loading = $state(true);
const request = componentAsyncState((value) => {
	loading = value;
});

$effect(() => {
	void botId;
	void reloadKey;
	void load();
});

async function load() {
	await request.run(
		async () =>
			(await botAttributeApi.memberRequests(
				botId,
				"pending",
			)) as MemberRequestsResp,
		(res) => {
			requests = res.requests ?? [];
		},
		() => {
			requests = [];
		},
	);
}

async function decide(id: number, decision: "approved" | "rejected") {
	try {
		const res = await botAttributeApi.decideMemberRequest(id, decision);
		if (!res.success) pushToast(res.message ?? "操作に失敗しました。", "error");
	} catch (err) {
		toastError(err, "通信エラーが発生しました。");
	}
	onchanged();
}
</script>

<section class="config-card card">
	<div class="column-header">
		<h3><span class="material-symbols-outlined header-icon-symbol">how_to_reg</span>利用申請（承認待ち）</h3>
	</div>
	<div class="section-body">
		<div class="row-list">
			{#if loading}
				<span class="field-sub">読み込み中…</span>
			{:else if requests.length === 0}
				<span class="field-sub">承認待ちの利用申請はありません。</span>
			{:else}
				{#each requests as r (r.id)}
					<div class="request-row">
						<span class="row-label">
							<span class="mono">{r.user_id}</span> @ ギルド {r.guild_id}
							{#if r.note}<br /><span class="note">📝 {r.note}</span>{/if}
						</span>
						<div class="actions">
							<AddButton onclick={() => decide(r.id, "approved")} icon="check" title="承認" />
							<DeleteButton
								onclick={() => decide(r.id, "rejected")}
								icon="close"
								title="却下"
								label="却下"
							/>
						</div>
					</div>
				{/each}
			{/if}
		</div>
	</div>
</section>

<style>
	.request-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		flex-wrap: wrap;
	}
	/* 申請行は表示名が無くIDが主役のため、.discord-tab .row-label .mono の縮小・減色を打ち消す */
	.row-label .mono {
		font-size: inherit;
		color: inherit;
	}
	.note {
		opacity: 0.8;
	}
	.actions {
		display: flex;
		gap: 4px;
	}
</style>
