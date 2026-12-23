<script lang="ts">
// 認証情報・MCP サーバーの一覧のカードの枠（上段に名前と操作、その下に許可の設定）。
import type { Snippet } from "svelte";

interface Props {
	/** 上段（左に名前、右に操作）。 */
	head: Snippet;
	children: Snippet;
}

let { head, children }: Props = $props();
</script>

<div class="glass int-card">
	<div class="int-card-head">
		{@render head()}
	</div>
	{@render children()}
</div>

<style>
	.int-card {
		padding: 12px 14px;
		border-radius: 8px;
	}
	.int-card-head {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 8px;
	}
</style>
