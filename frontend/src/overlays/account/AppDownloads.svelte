<script lang="ts">
// ─────────────────────────────────────────────────────────────────────────
// あなたの設定 > アプリのダウンロード。
// デスクトップ（Windows）と Android アプリの配布状況を出し、ダウンロードさせる。
// 以前は「ログイン中の端末」に同居していたが、端末の管理と配布を分けるためここへ移した
// （端末ページからはこのページへの導線だけを置く）。
// ─────────────────────────────────────────────────────────────────────────
import { onMount } from "svelte";
import { deviceApi } from "$lib/api/services";
import { ANDROID_APK_URL } from "$lib/api/services/deviceApi";
import { Icon } from "$lib/components/ui";

// デスクトップ配布状況。
let downloadAvailable = $state(false);
let downloadMeta = $state("確認中…");

// Android 配布状況。
let androidAvailable = $state(false);
let androidMeta = $state("確認中…");

onMount(() => {
	void loadDesktop();
	void loadAndroid();
});

async function loadDesktop() {
	downloadAvailable = false;
	downloadMeta = "確認中…";
	try {
		const res = await deviceApi.desktopInfo();
		if (res.success && res.available) {
			const mb = ((res.size ?? 0) / (1024 * 1024)).toFixed(1);
			const ver =
				res.version && res.version !== "unknown" ? `v${res.version} ・ ` : "";
			downloadMeta = `${ver}${mb} MB ・ Windows (x64)`;
			downloadAvailable = true;
		} else {
			downloadMeta = "現在配布できるビルドがありません";
		}
	} catch {
		downloadMeta = "配布情報の取得に失敗しました。";
	}
}

async function loadAndroid() {
	androidAvailable = false;
	androidMeta = "確認中…";
	try {
		const info = await deviceApi.androidInfo();
		if (info) {
			const mb = (info.size / (1024 * 1024)).toFixed(1);
			androidMeta = `v${info.versionName} ・ ${mb} MB ・ Android (APK)`;
			androidAvailable = true;
		} else {
			androidMeta = "現在配布できるビルドがありません";
		}
	} catch {
		androidMeta = "配布情報の取得に失敗しました。";
	}
}

function downloadAndroid() {
	if (!androidAvailable) return;
	window.location.href = ANDROID_APK_URL;
}

function download() {
	if (!downloadAvailable) return;
	window.location.href = "/api/desktop/download";
}
</script>

<section class="tab-view">
	<div class="view-actions-card card app-download-card">
		<div class="header-title">
			<h2 class="section-title">デスクトップアプリ</h2>
		</div>
		<div class="download-row">
			<button type="button" class="btn btn-primary" disabled={!downloadAvailable} onclick={download}>
				<Icon name="download" /> Windows版をダウンロード
			</button>
			<span class="field-sub download-meta">{downloadMeta}</span>
		</div>
	</div>

	<div class="view-actions-card card app-download-card">
		<div class="header-title">
			<h2 class="section-title">Android アプリ</h2>
			{#if androidAvailable}
				<p class="field-sub section-desc">
					インストール後、ログイン画面の「サーバー」に {window.location.origin} を入力してください
				</p>
			{/if}
		</div>
		<div class="download-row">
			<button type="button" class="btn btn-primary" disabled={!androidAvailable} onclick={downloadAndroid}>
				<Icon name="download" /> Android版をダウンロード
			</button>
			<span class="field-sub download-meta">{androidMeta}</span>
		</div>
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
	.download-row {
		margin-top: 2px;
		display: flex;
		align-items: center;
		gap: 16px;
		flex-wrap: wrap;
	}
	.app-download-card {
		flex-direction: column;
		align-items: stretch;
		gap: 10px;
	}
	.download-row .btn {
		min-height: 44px;
		padding-inline: 18px;
	}
	.download-meta {
		line-height: 1.5;
	}
</style>
