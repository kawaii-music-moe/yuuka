<script lang="ts">
// Google Drive バックアップ設定カード（旧 backup-config-form + btn-trigger-backup）。
// 所有 Bot ごとに、PIN コードで暗号化したバックアップ（ダウンロードと同じ形式）を置く。
// PIN 未設定のあいだは有効にできない（hasPin は親の BotBackupCards が持つ）。
// 「あなたの設定」は Bot を選ばずに開くため、現在値は GET /api/settings/backup から読む
// （/api/status は bot-scoped で、フォルダ ID もマスクされている）。

import { onMount } from "svelte";
import { settingsApi } from "$lib/api/services";
import { Button } from "$lib/components/ui";
import { pushToast, toastError } from "$lib/stores/toast";
import HelpTip from "../delivery/HelpTip.svelte";

interface Props {
	/** バックアップ用 PIN が設定済みか */
	hasPin: boolean;
}
let { hasPin }: Props = $props();

let loaded = $state(false);
let enabled = $state(false);
let folderId = $state("");
let intervalHours = $state(24);
let generations = $state(7);
let lastRun = $state<string | null>(null);
let triggering = $state(false);

async function load() {
	try {
		const c = await settingsApi.getBackup();
		enabled = !!c.enabled;
		folderId = c.folderId ?? "";
		intervalHours = c.intervalHours ?? 24;
		generations = c.generations ?? 7;
		lastRun = c.lastRunAt ?? null;
		loaded = true;
	} catch (err) {
		toastError(err, "バックアップ設定を読み込めませんでした。");
	}
}

onMount(() => {
	void load();
});

async function submit(e: SubmitEvent) {
	e.preventDefault();
	const hours = Math.min(Math.max(Number(intervalHours) || 24, 1), 720);
	const gens = Math.max(Number(generations) || 7, 1);
	try {
		const res = await settingsApi.updateBackup({
			enabled,
			folderId: folderId.trim(),
			intervalHours: hours,
			generations: gens,
		});
		if (res.success) {
			pushToast("バックアップ設定を保存しました。", "success");
			await load();
		} else {
			pushToast(`設定の保存に失敗しました: ${res.message ?? ""}`, "error");
		}
	} catch (err) {
		toastError(err, "通信エラーが発生しました。");
	}
}

async function trigger() {
	if (!hasPin) {
		pushToast("先にバックアップ用のPINコードを設定してください。", "error");
		return;
	}
	if (!enabled) {
		pushToast(
			"手動バックアップを実行するには、先にバックアップを有効にして設定を保存してください。",
			"error",
		);
		return;
	}
	triggering = true;
	try {
		const res = (await settingsApi.triggerBackup()) as {
			success: boolean;
			message?: string;
			url?: string;
		};
		if (res.success) {
			pushToast(
				`バックアップが完了しました！${res.url ? ` URL: ${res.url}` : ""}`,
				"success",
			);
			await load();
		} else {
			pushToast(`バックアップ失敗: ${res.message ?? ""}`, "error");
		}
	} catch (err) {
		toastError(err, "バックアップ処理中にエラーが発生しました。");
	} finally {
		triggering = false;
	}
}
</script>

<section class="config-card card backup-drive-card">
	<div class="column-header badge-right">
		<h3><span class="material-symbols-outlined header-icon-symbol">cloud_sync</span>Google Drive 自動バックアップ</h3>
		<span class="badge badge-accent">Beta</span>
	</div>
	<p class="description-text">
		あなたが作成した Bot ごとに、PIN コードで暗号化したバックアップを Google Drive に保存します（ダウンロードと同じ形式・世代は Bot ごとに管理）。
	</p>
	<form onsubmit={submit} class="backup-form">
		<div class="form-group checkbox-inline">
			<input type="checkbox" id="backup-enable" bind:checked={enabled} disabled={!hasPin && !enabled} />
			<label for="backup-enable">自動バックアップを有効にする</label>
		</div>
		<div class="form-group">
			<div class="label-row">
				<label for="backup-folder-id">バックアップ先フォルダID または フォルダURL</label>
				<HelpTip id="backup-folder-help" label="空の場合" text="空の場合はマイドライブ直下に保存" />
			</div>
			<input
				type="text"
				id="backup-folder-id"
				placeholder="フォルダID または https://drive.google.com/drive/folders/..."
				bind:value={folderId}
			/>
		</div>
		<div class="form-row">
			<div class="form-group">
				<label for="backup-interval-hours">実行間隔 (時間 / 1〜720)</label>
				<input type="number" id="backup-interval-hours" min="1" max="720" placeholder="24" bind:value={intervalHours} />
			</div>
			<div class="form-group">
				<label for="backup-generations">保持する世代数</label>
				<input type="number" id="backup-generations" min="1" placeholder="7" bind:value={generations} />
			</div>
		</div>
		<div class="field-sub last-run">最終実行: {lastRun || "—"}</div>
		<div class="backup-actions">
			<Button type="submit" variant="primary" block disabled={!loaded}>設定を保存</Button>
			<Button variant="secondary" block onclick={trigger} disabled={triggering}>
				{triggering ? "バックアップ実行中..." : "今すぐバックアップ実行"}
			</Button>
		</div>
	</form>
</section>

<style>
	.backup-drive-card {
		margin-top: 16px;
	}
	.backup-form {
		display: flex;
		flex-direction: column;
		gap: 12px;
		margin-top: 16px;
	}
	.last-run {
		margin-top: 4px;
	}
	.backup-actions {
		display: flex;
		gap: 10px;
		margin-top: 8px;
	}
</style>
