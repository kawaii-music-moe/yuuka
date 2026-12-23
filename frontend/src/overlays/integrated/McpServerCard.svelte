<script lang="ts">
// 登録済み MCP サーバー 1 件の表示。操作はすべて親（IntegratedOverlay）に渡す。
import type {
	IntegratedBotView,
	IntegratedMcpServerView,
	McpServerView,
} from "$lib/api/types";
import { Button } from "$lib/components/ui";
import IntCard from "./IntCard.svelte";
import IntGrantChips from "./IntGrantChips.svelte";

interface Props {
	server: IntegratedMcpServerView;
	/** 認証の状態・画面付きツール。取得が終わるまでと、取得できなかったときは無い。 */
	detail: McpServerView | undefined;
	bots: IntegratedBotView[];
	grantedIds: Set<string>;
	ongrant: (botId: string, granted: boolean) => void;
	onauthorize: () => void;
	ondisconnect: () => void;
	onrefresh: () => void;
	ontoggle: () => void;
	ondelete: () => void;
	onopenapp: (tool: string) => void;
}

let {
	server,
	detail,
	bots,
	grantedIds,
	ongrant,
	onauthorize,
	ondisconnect,
	onrefresh,
	ontoggle,
	ondelete,
	onopenapp,
}: Props = $props();

/** 認証の状態の表示文言。 */
function authText(auth: McpServerView["auth"] | undefined): string {
	if (!auth) return "";
	if (auth.mode === "bearer") return "トークン認証";
	if (auth.mode === "oauth") return "OAuth 認可済み";
	return auth.authorization_required ? "認可が必要" : "認証なし";
}
const authLabel = $derived(authText(detail?.auth));
// 画面（ui:// リソース）を持つツール。
const appTools = $derived(
	(detail?.tools ?? []).filter((t) => t.ui_resource_uri),
);
</script>

<IntCard>
	{#snippet head()}
		<div class="int-mcp-info">
			<strong>{server.name}</strong>
			<span class="int-mcp-state" class:on={server.enabled}
				>{server.enabled ? "有効" : "無効"}</span
			>
			{#if authLabel}
				<span
					class="int-mcp-state"
					class:warn={detail?.auth.authorization_required &&
						detail?.auth.mode === "none"}>{authLabel}</span
				>
			{/if}
			<div class="int-mcp-url">{server.endpoint_url} ・ {server.tools} tools</div>
		</div>
		<div class="int-mcp-actions">
			{#if detail?.can_manage && detail?.auth.mode === "none"}
				<Button variant="secondary" small onclick={onauthorize}>OAuthで認可</Button>
			{/if}
			{#if detail?.can_manage && detail?.auth.mode === "oauth"}
				<Button variant="secondary" small onclick={ondisconnect}>認可を解除</Button>
			{/if}
			<Button variant="secondary" small onclick={onrefresh}>Tool再取得</Button>
			<Button variant="secondary" small onclick={ontoggle}
				>{server.enabled ? "無効化" : "有効化"}</Button
			>
			<Button variant="secondary" small onclick={ondelete}>削除</Button>
		</div>
	{/snippet}
	{#if detail?.can_manage && server.enabled && appTools.length > 0}
		<div class="int-mcp-apps">
			<span class="int-mcp-apps-label">画面:</span>
			{#each appTools as t (t.name)}
				<Button
					variant="secondary"
					small
					title={t.description || t.name}
					onclick={() => onopenapp(t.name)}>{t.name}</Button
				>
			{/each}
		</div>
	{/if}
	<IntGrantChips {bots} {grantedIds} ontoggle={ongrant} />
</IntCard>

<style>
	.int-mcp-info {
		min-width: 0;
	}
	.int-mcp-state {
		font-size: 0.72rem;
		color: #71717a;
	}
	.int-mcp-state.on {
		color: #10b981;
	}
	.int-mcp-state.warn {
		color: #f59e0b;
	}
	.int-mcp-apps {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px;
		margin: 8px 0 4px;
	}
	.int-mcp-apps-label {
		font-size: 0.72rem;
		color: var(--color-zinc-muted, #a1a1aa);
	}
	.int-mcp-url {
		font-size: 0.72rem;
		color: var(--color-zinc-muted, #a1a1aa);
		word-break: break-all;
	}
	.int-mcp-actions {
		display: flex;
		gap: 6px;
		flex-shrink: 0;
	}
</style>
