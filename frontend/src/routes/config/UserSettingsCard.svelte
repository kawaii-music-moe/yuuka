<script lang="ts">
// 時刻と通知（ユーザー個別・全Bot共通）カード（旧 user-settings-form + fetchConfigSettings の user 部分）。
// 「あなたの設定」は Bot を選ばずに開くため、初期値は bot-scoped の /api/status ではなく
// GET /api/settings/user から読む。保存は POST /api/settings/user。

import { onMount } from "svelte";
import { deviceApi, settingsApi } from "$lib/api/services";
import { Button } from "$lib/components/ui";
import { pushToast, toastError } from "$lib/stores/toast";
import TargetField, { type TargetType } from "../delivery/TargetField.svelte";

let loaded = $state(false);
let richReply = $state(true);
let remindDefault = $state(10);
let notifyType = $state<TargetType>("dm");
let notifyId = $state("");
// Discord を使わず、通知を Web の受信箱（下の「通知一覧」）で受け取る。
let webOnly = $state(false);
// 選べる送り先。DM・チャンネルは Discord 連携中だけ、デバイスは Android アプリでログイン中の端末があるときだけ。
let discordLinked = $state(false);
let devices = $state<{ value: string; label: string }[]>([]);
const targetOptions = $derived([
	...(discordLinked
		? [
				{ value: "dm" as const, label: "DM" },
				{ value: "channel" as const, label: "チャンネル" },
			]
		: []),
	...(devices.length > 0
		? [{ value: "device" as const, label: "デバイス" }]
		: []),
]);
const noTarget = $derived(targetOptions.length === 0);

// 選べなくなった送り先（Discord の連携解除・端末のログアウト）は、選べるものへ寄せる。
$effect(() => {
	if (!loaded || noTarget) return;
	if (!targetOptions.some((o) => o.value === notifyType)) {
		notifyType = targetOptions[0].value;
		notifyId = "";
	}
	if (notifyType === "device" && !devices.some((d) => d.value === notifyId)) {
		notifyId = devices[0]?.value ?? "";
	}
});

async function loadTargets() {
	const [link, list] = await Promise.allSettled([
		settingsApi.discordLink(),
		deviceApi.list(),
	]);
	discordLinked = link.status === "fulfilled" && link.value.linked;
	devices =
		list.status === "fulfilled"
			? (list.value.devices ?? [])
					.filter((d) => d.client === "android")
					.map((d) => ({
						value: String(d.id),
						label: d.device_name || `端末 #${d.id}`,
					}))
			: [];
}

onMount(async () => {
	try {
		const [c] = await Promise.all([
			settingsApi.getUserSettings(),
			loadTargets(),
		]);
		richReply = c.richReplyEnabled !== false;
		remindDefault = c.remindDefaultMinutes ?? 10;
		const t = c.notifyTarget?.type;
		notifyType = t === "channel" || t === "device" ? t : "dm";
		notifyId = c.notifyTarget?.id ?? "";
		webOnly = c.notifyTarget?.type === "web";
		loaded = true;
	} catch (err) {
		toastError(err, "設定を読み込めませんでした。");
	}
});

async function submit(e: SubmitEvent) {
	e.preventDefault();
	const payload: Record<string, unknown> = {
		richReplyEnabled: richReply,
		remindDefaultMinutes: Number(remindDefault) || 0,
		notifyTargetType: webOnly || noTarget ? "web" : notifyType,
		notifyTargetId: notifyId.trim(),
	};
	try {
		const res = await settingsApi.updateUserSettings(payload);
		pushToast(
			res.message ?? "時刻と通知の設定を保存しました。",
			res.success ? "success" : "error",
		);
	} catch (err) {
		toastError(err, "設定の保存に失敗しました。");
	}
}
</script>

<section class="config-card card">
	<div class="column-header">
		<h3><span class="material-symbols-outlined header-icon-symbol">tune</span>時刻と通知</h3>
	</div>
	<p class="description-text">あなたのすべてのBotに共通の設定です。</p>
	<form onsubmit={submit} class="user-form">
		<div class="form-group">
			<label for="user-remind-default">リマインド既定 (分前)</label>
			<input type="number" id="user-remind-default" min="0" placeholder="10" bind:value={remindDefault} />
		</div>
		<div class="form-group">
			<label for="user-notify-type">通知先</label>
			<div class="checkbox-inline">
				<input type="checkbox" id="user-notify-web" bind:checked={webOnly} />
				<label for="user-notify-web">Web の通知一覧で受け取る（Discord に送らない）</label>
			</div>
			{#if !webOnly}
				<TargetField
					id="user-notify-type"
					idInputId="user-notify-id"
					options={targetOptions}
					{devices}
					disabled={noTarget}
					placeholder="Discord 連携か Android アプリのログインが必要です"
					bind:type={notifyType}
					bind:targetId={notifyId}
				/>
			{/if}
		</div>
		<div class="form-group checkbox-inline">
			<input type="checkbox" id="user-rich-reply" bind:checked={richReply} />
			<label for="user-rich-reply">リッチ返信 (Embed表示) を有効にする</label>
		</div>
		<Button type="submit" variant="primary" disabled={!loaded}>保存</Button>
	</form>
</section>

<style>
	.user-form {
		display: flex;
		flex-direction: column;
		gap: 12px;
		margin-top: 16px;
	}
</style>
