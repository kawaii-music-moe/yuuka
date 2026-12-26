<script lang="ts">
// ─────────────────────────────────────────────────────────────────────────
// あなたの設定 > ログイン中の端末（旧 Bot設定の「接続端末」タブ。旧 app.js buildDeviceCard /
//   fetchDevices + index.html #tab-devices を移植）。
//
// デバイス系は user-scoped（deviceApi は scope:'user'、botId を付けない）。activeBot 非依存なので
//   Bot設定ではなくアカウント側に置く。認可済み端末の一覧・失効を扱う。
//   アプリの配布は「アプリのダウンロード」（AppDownloads）に分け、ここには導線だけを置く。
// ─────────────────────────────────────────────────────────────────────────
import { onMount } from "svelte";
import { deviceApi } from "$lib/api/services";
import type { DesktopDevice } from "$lib/api/services/deviceApi";
import { confirmDialog, EmptyState, Icon } from "$lib/components/ui";
import { navigateTo } from "$lib/router";
import { pushToast, toastError } from "$lib/stores/toast";
import DeviceCard from "./DeviceCard.svelte";

let devices = $state<DesktopDevice[]>([]);
let loaded = $state(false);
let loadError = $state(false);

onMount(() => {
	void loadDevices();
});

async function loadDevices() {
	loadError = false;
	try {
		const res = await deviceApi.list();
		devices = res.success ? (res.devices ?? []) : [];
	} catch {
		devices = [];
		loadError = true;
	} finally {
		loaded = true;
	}
}

async function revoke(id: number) {
	const ok = await confirmDialog({
		message: "この端末のアクセスを失効しますか？",
		danger: true,
		confirmLabel: "失効",
	});
	if (!ok) return;
	try {
		const res = await deviceApi.revoke(id);
		if (!res.success) {
			pushToast(res.message ?? "端末の失効に失敗しました。", "error");
		}
	} catch (err) {
		toastError(err, "端末の失効に失敗しました。");
	}
	await loadDevices();
}
</script>

<section class="tab-view">
	<!-- アプリの配布は別ページ。ここには導線だけを置く -->
	<button type="button" class="apps-link" onclick={() => navigateTo("/account/apps")}>
		<Icon name="install_desktop" />
		<span class="apps-link-text">
			<span class="apps-link-label">アプリのダウンロード</span>
			<span class="field-sub">デスクトップ（Windows）・Android アプリはこちら</span>
		</span>
		<Icon name="chevron_right" class="apps-link-chevron" />
	</button>

	<div class="view-actions-card card">
		<div class="header-title">
			<h2 class="section-title">接続端末</h2>
			<p class="field-sub section-desc">
				心当たりのない端末は失効してください
			</p>
		</div>
	</div>

	<div class="list-container">
		{#if devices.length > 0}
			{#each devices as d (d.id)}
				<DeviceCard device={d} onrevoke={revoke} />
			{/each}
		{:else if loaded && loadError}
			<div class="glass load-error">端末一覧の取得に失敗しました。</div>
		{:else if loaded}
			<EmptyState
				icon="devices"
				message="接続中の端末はありません。"
			/>
		{/if}
	</div>
</section>

<style>
	.section-title {
		font-size: 1.05rem;
		margin: 0;
	}
	.section-desc {
		margin-top: 4px;
	}
	.apps-link {
		display: flex;
		align-items: center;
		gap: 14px;
		width: 100%;
		padding: 16px 12px;
		margin-bottom: 8px;
		text-align: left;
		font: inherit;
		color: var(--text-primary);
		background: none;
		border: 1px solid var(--border-divider);
		border-radius: var(--radius);
		cursor: pointer;
		transition: background-color 0.15s ease;
	}
	.apps-link:hover,
	.apps-link:focus-visible {
		background-color: var(--surface-1dp);
	}
	.apps-link-text {
		display: flex;
		flex-direction: column;
		gap: 4px;
		min-width: 0;
	}
	.apps-link-label {
		font-weight: 600;
	}
	.apps-link :global(.apps-link-chevron) {
		margin-left: auto;
		flex-shrink: 0;
		color: var(--text-secondary);
	}
	.load-error {
		padding: 16px;
	}
</style>
