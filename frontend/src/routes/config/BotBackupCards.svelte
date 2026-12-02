<script lang="ts">
// バックアップと移行（あなたの設定 › バックアップと移行）。
// バックアップは Bot 単位。あらかじめ設定した PIN コードで暗号化し、
//   - 手元へのダウンロード（Bot を選ぶだけ。PIN の入力は不要）
//   - Google Drive への自動バックアップ（BackupCard。所有 Bot ごとに 1 ファイル）
// のどちらも同じ形式のファイルになる。そのファイルと PIN から、新しい Bot として追加できる。
import { onMount } from "svelte";
import { botApi, settingsApi } from "$lib/api/services";
import type { BotView } from "$lib/api/types";
import { Badge, Button, Icon, SecretInput } from "$lib/components/ui";
import { currentUser } from "$lib/stores/session";
import { pushToast, toastError } from "$lib/stores/toast";
import BackupCard from "./BackupCard.svelte";
import BotPicker, { type BotPickerItem } from "./BotPicker.svelte";
import { isDefaultBot } from "./configTypes";

const PIN_PATTERN = /^\d{6,12}$/;

let hasPin = $state(false);
let pinLoaded = $state(false);

// ── PIN の設定 ──
let pin = $state("");
let pinConfirm = $state("");
let savingPin = $state(false);

// ── ダウンロード ──
let bots = $state<BotView[]>([]);
let botId = $state("");
let downloading = $state(false);
const ownedItems = $derived<BotPickerItem[]>(
	bots.map((b) => ({
		id: b.id,
		name: b.name || b.id,
		avatarUrl: b.discord_avatar_url,
	})),
);

// ── 取り込み ──
let importFile = $state<File | null>(null);
let importPin = $state("");
let importing = $state(false);
let fileInput = $state<HTMLInputElement>();

async function loadPinState() {
	try {
		const res = await settingsApi.getBackup();
		hasPin = !!res.hasPin;
		pinLoaded = true;
	} catch (err) {
		toastError(err, "バックアップ設定を読み込めませんでした。");
	}
}

async function loadBots() {
	try {
		const res = await botApi.list();
		const me = $currentUser?.discordId ?? "";
		bots = (res.bots ?? []).filter(
			(b) => !isDefaultBot(b.id) && b.user_id === me,
		);
		if (!bots.some((b) => b.id === botId)) botId = bots[0]?.id ?? "";
	} catch (err) {
		toastError(err, "Bot の一覧を読み込めませんでした。");
	}
}

onMount(() => {
	void loadPinState();
	void loadBots();
});

async function savePin(e: SubmitEvent) {
	e.preventDefault();
	if (!PIN_PATTERN.test(pin)) {
		pushToast("PINコードは6〜12桁の半角数字で入力してください。", "error");
		return;
	}
	if (pin !== pinConfirm) {
		pushToast("確認用PINコードが一致しません。", "error");
		return;
	}
	savingPin = true;
	try {
		const res = await settingsApi.setBackupPin(pin);
		pushToast(res.message ?? "PINコードを設定しました。", "success");
		pin = "";
		pinConfirm = "";
		hasPin = true;
	} catch (err) {
		toastError(err, "PINコードを設定できませんでした。");
	} finally {
		savingPin = false;
	}
}

async function download() {
	if (!botId || !hasPin) return;
	downloading = true;
	try {
		const { blob, filename } = await settingsApi.downloadBotBackup(botId);
		const url = URL.createObjectURL(blob);
		const link = document.createElement("a");
		link.href = url;
		link.download = filename ?? "yuuka-bot.yuuka";
		link.click();
		URL.revokeObjectURL(url);
		pushToast(
			"バックアップを作成しました。PINコードとは別に保管してください。",
			"success",
		);
	} catch (err) {
		toastError(err, "バックアップを作成できませんでした。");
	} finally {
		downloading = false;
	}
}

function pickFile(e: Event) {
	importFile = (e.currentTarget as HTMLInputElement).files?.[0] ?? null;
}

async function importBackup(e: SubmitEvent) {
	e.preventDefault();
	if (!importFile) {
		pushToast("バックアップファイルを選んでください。", "error");
		return;
	}
	if (!PIN_PATTERN.test(importPin)) {
		pushToast("PINコードは6〜12桁の半角数字で入力してください。", "error");
		return;
	}
	let pkg: unknown;
	try {
		pkg = JSON.parse(await importFile.text());
	} catch {
		pushToast("バックアップファイルとして読み込めませんでした。", "error");
		return;
	}
	importing = true;
	try {
		const res = await settingsApi.importBotBackup(importPin, pkg);
		pushToast(
			res.message ?? "バックアップから Bot を追加しました。",
			"success",
		);
		importFile = null;
		importPin = "";
		if (fileInput) fileInput.value = "";
		await loadBots();
	} catch (err) {
		toastError(err, "バックアップから Bot を追加できませんでした。");
	} finally {
		importing = false;
	}
}
</script>

<!-- 1. PIN コード（あらかじめ設定。バックアップの暗号化に使う） -->
<section class="config-card card backup-section">
	<div class="column-header badge-right">
		<h3><Icon name="password" class="header-icon-symbol" />バックアップ用 PIN コード</h3>
		{#if pinLoaded}
			<Badge tone={hasPin ? "status-sent" : "status-pending"}>{hasPin ? "設定済み" : "未設定"}</Badge>
		{/if}
	</div>
	<p class="description-text">
		Bot のバックアップはこの PIN コードで暗号化されます。復元するときに入力するので、忘れないように控えてください。変更すると、これ以降に作るバックアップが新しい PIN コードで開けるようになります（作成済みのファイルは作成時の PIN コードのままです）。
	</p>
	<form onsubmit={savePin} class="backup-form">
		<div class="form-row">
			<div class="form-group">
				<label for="backup-pin">PINコード（6〜12桁の数字）</label>
				<SecretInput id="backup-pin" inputmode="numeric" minlength={6} maxlength={12} required bind:value={pin} />
			</div>
			<div class="form-group">
				<label for="backup-pin-confirm">PINコード（確認）</label>
				<SecretInput id="backup-pin-confirm" inputmode="numeric" minlength={6} maxlength={12} required bind:value={pinConfirm} />
			</div>
		</div>
		<div>
			<Button type="submit" variant="primary" disabled={savingPin}>
				{hasPin ? "PINコードを変更" : "PINコードを設定"}
			</Button>
		</div>
	</form>
</section>

<!-- 2. Bot のバックアップをダウンロード -->
<section class="config-card card backup-section">
	<div class="column-header">
		<h3><Icon name="download" class="header-icon-symbol" />Bot のバックアップをダウンロード</h3>
	</div>
	<p class="description-text">
		Bot の設定・人格・会話の記憶・タスクなどの業務データを、Bot ごとに 1 つのファイルにまとめます。Discord トークンや Bot 専用の API キーは含まれません。
	</p>
	{#if ownedItems.length === 0}
		<div class="field-sub">バックアップできる Bot（あなたが作成した Bot）がありません。</div>
	{:else}
		<div class="backup-download-row">
			<div class="backup-bot">
				<BotPicker bots={ownedItems} bind:value={botId} label="バックアップする Bot を選ぶ" />
			</div>
			<Button variant="primary" class="backup-download" onclick={download} disabled={!hasPin || downloading || !botId}>
				<Icon name="download" />{downloading ? "作成中…" : "ダウンロード"}
			</Button>
		</div>
		{#if pinLoaded && !hasPin}
			<div class="field-sub backup-hint">先に PIN コードを設定してください。</div>
		{/if}
	{/if}
</section>

<!-- 3. Google Drive への自動バックアップ（所有 Bot ごとに同じ形式のファイルを置く） -->
<BackupCard {hasPin} />

<!-- 4. バックアップから Bot を追加 -->
<section class="config-card card backup-section">
	<div class="column-header">
		<h3><Icon name="upload_file" class="header-icon-symbol" />バックアップから Bot を追加</h3>
	</div>
	<p class="description-text">
		ダウンロードしたファイル（または Google Drive に保存されたファイル）と、作成時の PIN コードから、新しい Bot として追加します。元の Bot は変更されません。
	</p>
	<form onsubmit={importBackup} class="backup-form">
		<div class="form-group">
			<label for="backup-import-file">バックアップファイル（.yuuka）</label>
			<input
				id="backup-import-file"
				type="file"
				accept=".yuuka,application/json"
				bind:this={fileInput}
				onchange={pickFile}
			/>
		</div>
		<div class="form-group backup-pin-field">
			<label for="backup-import-pin">PINコード</label>
			<SecretInput id="backup-import-pin" inputmode="numeric" minlength={6} maxlength={12} required bind:value={importPin} />
		</div>
		<div>
			<Button type="submit" variant="primary" disabled={importing || !importFile}>
				<Icon name="add" />{importing ? "追加中…" : "Bot を追加"}
			</Button>
		</div>
	</form>
</section>

<style>
	.backup-section {
		margin-top: 16px;
	}
	.backup-form {
		display: flex;
		flex-direction: column;
		gap: 12px;
		margin-top: 12px;
	}
	.backup-download-row {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-top: 12px;
	}
	.backup-bot {
		flex: 1 1 auto;
		min-width: 0;
		max-width: 360px;
	}
	.backup-download-row :global(.backup-download) {
		flex-shrink: 0;
		white-space: nowrap;
	}
	.backup-hint {
		margin-top: 8px;
	}
	.backup-pin-field {
		max-width: 320px;
	}
</style>
