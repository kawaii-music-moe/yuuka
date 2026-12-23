<script lang="ts" module>
import { integratedApi, settingsApi } from "$lib/api/services";

/** undefined = 未取得 / null = 画像なし。画面遷移ごとに取り直さないようモジュールで共有する。 */
let avatarCache: string | null | undefined;

/** アイコン画像: Google（primary 優先）→ Discord の順に、取れた方を使う。 */
async function loadAvatar(): Promise<string | null> {
	const [g, d] = await Promise.allSettled([
		integratedApi.overview(),
		settingsApi.discordLink(),
	]);
	if (g.status === "fulfilled") {
		const accounts = g.value.googleAccounts ?? [];
		const primary = accounts.find((a) => a.is_primary) ?? accounts[0];
		const pic =
			primary?.picture_url ?? accounts.find((a) => a.picture_url)?.picture_url;
		if (pic) return pic;
	}
	if (d.status === "fulfilled" && d.value.linked && d.value.avatarUrl)
		return d.value.avatarUrl;
	return null;
}
</script>

<script lang="ts">
// ─────────────────────────────────────────────────────────────────────────
// SidebarUserPanel — 左サイドバー最下部のユーザーパネル（HomeSidebar / BotShell 共通）。
// アイコン画像 + 表示名（ID は出さない）+ Client（PWA）への移動 + ログアウト。
// ─────────────────────────────────────────────────────────────────────────
import { authApi } from "$lib/api/services";
import { Icon } from "$lib/components/ui";
import { releasePushSubscription } from "$lib/pushSubscription";
import { navigateTo } from "$lib/router";
import { selectBot } from "$lib/stores/activeBot";
import { currentUser } from "$lib/stores/session";

const userDisplay = $derived(
	$currentUser ? $currentUser.username : "ロード中...",
);

let avatarUrl = $state<string | null>(avatarCache ?? null);
let avatarFailed = $state(false);
$effect(() => {
	if (!$currentUser || avatarCache !== undefined) return;
	void loadAvatar().then((url) => {
		avatarCache = url;
		avatarUrl = url;
	});
});

async function logout(): Promise<void> {
	await releasePushSubscription().catch(() => {});
	try {
		await authApi.logout();
	} catch {
		/* ローカル破棄を優先 */
	}
	avatarCache = undefined;
	avatarUrl = null;
	selectBot(null);
	currentUser.set(null);
	navigateTo("/login");
}
</script>

<div class="sidebar-user-panel">
	<div class="sidebar-user-info" title={userDisplay}>
		{#if avatarUrl && !avatarFailed}
			<img
				class="sidebar-user-avatar"
				src={avatarUrl}
				alt=""
				width="24"
				height="24"
				referrerpolicy="no-referrer"
				onerror={() => (avatarFailed = true)}
			/>
		{:else}
			<Icon name="account_circle" class="sidebar-user-fallback" />
		{/if}
		<span class="sidebar-user-name">{userDisplay}</span>
	</div>
	<div class="sidebar-user-actions">
		<a
			class="btn-icon"
			href="/"
			title="Client を開く"
			aria-label="Client（PWA）を開く"
		>
			<Icon name="chat" />
		</a>
		<button
			type="button"
			class="btn-icon"
			title="ログアウト"
			aria-label="ログアウト"
			onclick={logout}
		>
			<Icon name="logout" />
		</button>
	</div>
</div>

<style>
	.sidebar-user-avatar {
		width: 24px;
		height: 24px;
		border-radius: 50%;
		object-fit: cover;
		flex-shrink: 0;
	}
	.sidebar-user-info :global(.sidebar-user-fallback) {
		font-size: 22px;
	}
	a.btn-icon {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		color: inherit;
	}
</style>
