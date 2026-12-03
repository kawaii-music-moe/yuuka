<script lang="ts">
// Discord 連携（後から連携・解除）。docs/design/optional_discord.md §5。連携サービス › Discord に置く。
// 連携は Discord の認可画面へのページ遷移で行い、戻ってきたら ?discord=... で結果を伝える。
import { onMount } from "svelte";
import { settingsApi } from "$lib/api/services";
import { Button, confirmDialog, Icon } from "$lib/components/ui";
import { pushToast, toastError } from "$lib/stores/toast";
import LinkedAccountRow from "./LinkedAccountRow.svelte";

let loaded = $state(false);
let linked = $state(false);
let discordId = $state<string | null>(null);
let displayName = $state<string | null>(null);
let avatarUrl = $state<string | null>(null);| null>(null);
let available = $state(false);

const RESULTS: Record<string, [string, "success" | "error" | "info"]> = {
	linked: ["Discord を連携しました。", "success"],
	conflict: [
		"この Discord アカウントは別のユーザーに連携されています。管理者に問い合わせてください。",
		"error",
	],
	cancelled: ["Discord の連携を取りやめました。", "info"],
	error: ["Discord を連携できませんでした。もう一度お試しください。", "error"],
	unavailable: ["Discord 連携は設定されていません。", "error"],
};

async function load(): Promise<void> {
	try {
		const res = await settingsApi.discordLink();
		linked = res.linked;
		discordId = res.discordId ?? null;
		displayName = res.displayName ?? null;
		avatarUrl = res.avatarUrl ?? null;
		available = res.available;
		loaded = true;
	} catch (err) {
		toastError(err, "Discord 連携の状態を読み込めませんでした。");
	}
}

onMount(() => {
	const params = new URLSearchParams(window.location.search);
	const result = params.get("discord");
	if (result && RESULTS[result]) {
		const [message, kind] = RESULTS[result];
		pushToast(message, kind);
		params.delete("discord");
		const query = params.toString();
		const url = `${window.location.pathname}${query ? `?${query}` : ""}`;
		window.history.replaceState(window.history.state, "", url);
	}
	load();
});

function startLink(): void {
	window.location.assign("/api/me/discord/link/start");
}

async function unlink(): Promise<void> {
	const ok = await confirmDialog({
		message:
			"Discord の連携を解除しますか？\nDiscord の Bot との会話や DM 通知は使えなくなり、通知は Web の通知一覧に届くようになります。",
		danger: true,
		confirmLabel: "解除",
	});
	if (!ok) return;
	try {
		const res = await settingsApi.unlinkDiscord();
		if (res.message) pushToast(res.message, "success");
		await load();
	} catch (err) {
		toastError(err);
	}
}
</script>

<!-- 見出しはページ側（連携サービス › Discord）に出るので、カード内には置かない。 -->
<div class="config-card card discord-link-card">
	{#if loaded}
		<p class="description-text">
			Discord を連携すると、Discord の Bot との会話や DM での通知が使えます（任意）。
		</p>
		{#if linked && discordId}
			<LinkedAccountRow name={displayName} sub={discordId} {avatarUrl}>
				{#snippet actions()}
					<Button variant="secondary" small onclick={unlink}>連携を解除</Button>
				{/snippet}
			</LinkedAccountRow>
		{:else if available}
			<Button variant="secondary" block onclick={startLink}>
				<Icon name="add" size={16} /> Discord アカウントを追加
			</Button>
		{:else}
			<p class="description-text">このサーバーでは Discord 連携が設定されていません。</p>
		{/if}
	{/if}
</div>
