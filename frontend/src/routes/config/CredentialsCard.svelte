<script lang="ts">
// このBotが使える認証情報カード（読み取り専用。旧 fetchCredentialsSettings）。
// 登録・Bot別の許可は「連携サービス › 認証情報」（IntegratedOverlay）へ誘導するのみ。
import { credentialApi } from "$lib/api/services";
import { componentAsyncState } from "$lib/componentAsyncState";
import { withBasePath } from "$lib/router";
import type { CredentialRow, CredentialsResp } from "./configTypes";

interface Props {
	/** botId 変更で付与状況を再取得（/api/credentials は bot-scoped） */
	botId: string;
}
let { botId }: Props = $props();

let rows = $state<CredentialRow[]>([]);

const request = componentAsyncState();

$effect(() => {
	void botId;
	void load();
});

async function load() {
	await request.run(
		async () => (await credentialApi.list()) as CredentialsResp,
		(res) => {
			rows = res.success ? (res.credentials ?? []) : [];
		},
		() => {
			rows = [];
		},
	);
}

function serviceOf(c: CredentialRow): string {
	return c.service_name ?? c.serviceName ?? "";
}
function updatedOf(c: CredentialRow): string {
	return c.updated_at ?? c.updatedAt ?? "";
}
</script>

<section class="config-card card">
	<div class="column-header badge-right">
		<h3><span class="material-symbols-outlined header-icon-symbol">lock</span>認証情報</h3>
		<span class="badge badge-accent">読み取り専用</span>
	</div>

	<div class="table-responsive">
		<table class="data-table">
			<thead>
				<tr>
					<th>対象サービス名</th>
					<th>ユーザー名 (ID)</th>
					<th>パスワード</th>
					<th>URL</th>
					<th>最終更新</th>
				</tr>
			</thead>
			<tbody>
				{#if rows.length > 0}
					{#each rows as c, i (serviceOf(c) + i)}
						<tr>
							<td class="td-service">{serviceOf(c)}</td>
							<td class="td-mono">{c.username ?? ""}</td>
							<td class="td-mono td-muted">••••••••••••</td>
							<td class="td-url" title={c.url ?? ""}>{c.url || "—"}</td>
							<td class="td-date">{updatedOf(c)}</td>
						</tr>
					{/each}
				{:else}
					<tr>
						<td colspan="5" class="table-empty">利用可能なAI認証情報はありません。</td>
					</tr>
				{/if}
			</tbody>
		</table>
	</div>

	<div class="cred-footer">
		<span class="field-sub">登録と、使わせるBotの切り替えは「連携サービス › 認証情報」で行います。</span>
		<a href={withBasePath("/integrated/credentials")} class="btn btn-secondary btn-sm">連携サービスへ</a>
	</div>
</section>

<style>
	.table-responsive {
		margin-top: 16px;
	}
	.data-table th {
		text-align: left;
		padding: 10px;
		font-weight: 500;
		font-size: 0.85rem;
	}
	.data-table td {
		padding: 12px 10px;
		font-size: 0.85rem;
	}
	.td-service {
		font-weight: 700;
	}
	.td-mono {
		font-family: var(--font-family-mono);
	}
	.td-muted {
		color: var(--color-zinc-muted);
	}
	.td-url {
		font-size: 0.78rem;
		font-family: var(--font-family-mono);
		max-width: 200px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.td-date {
		font-size: 0.75rem;
		color: var(--color-zinc-muted);
	}
	.cred-footer {
		margin-top: 18px;
		display: flex;
		justify-content: flex-end;
		align-items: center;
		gap: 12px;
	}
</style>
