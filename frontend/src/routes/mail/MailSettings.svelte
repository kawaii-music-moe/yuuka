<script lang="ts">
import { onDestroy } from "svelte";
import { asyncState } from "$lib/asyncState";
// メールの要約の設定と状態。初めて有効にするときは、本文の送り先と保存を説明して同意をもらう。

import { mailApi, settingsApi } from "$lib/api/services";
import type { MailSettingsInput, MailSettingsView } from "$lib/api/types";
import {
	Button,
	Checkbox,
	confirmDialog,
	Icon,
	Modal,
} from "$lib/components/ui";
import { pushToast, toastError } from "$lib/stores/toast";
import CronField from "../delivery/CronField.svelte";
import {
	deliveryLabel,
	STATUS_LABELS,
	setupBlocker,
	syncNotice,
} from "./mailUtils";

let view = $state<MailSettingsView | null>(null);
let failed = $state(false);
let saving = $state(false);
let digestCron = $state("");
let urgentEnabled = $state(true);
let retentionDays = $state(30);

// 有効にするときの説明と同意
let consentOpen = $state(false);
let consent = $state(false);

const blocker = $derived(view ? setupBlocker(view) : null);
const notice = $derived(view?.settings.enabled ? syncNotice(view.sync) : null);
const statuses = $derived(
	view
		? Object.entries(STATUS_LABELS)
				.map(([key, label]) => ({ label, count: view?.counts[key] ?? 0 }))
				.filter((s) => s.count > 0)
		: [],
);

const request = asyncState();
onDestroy(() => request.cancel());

async function load() {
	await request.run(
		() => mailApi.settings(),
		(res) => {
			view = res;
			failed = false;
			digestCron = res.settings.digestCron;
			urgentEnabled = res.settings.urgentEnabled;
			retentionDays = res.settings.retentionDays;
		},
		(e) => {
			failed = true;
			toastError(e);
		},
	);
}

async function save(body: MailSettingsInput): Promise<boolean> {
	saving = true;
	try {
		const res = await mailApi.saveSettings(body);
		pushToast(res.message ?? "保存しました。", "success");
		await load();
		return true;
	} catch (e) {
		toastError(e);
		return false;
	} finally {
		saving = false;
	}
}

function openConsent() {
	consent = false;
	consentOpen = true;
}

async function enable() {
	if (await save({ enabled: true, consent })) consentOpen = false;
}

async function disable() {
	const ok = await confirmDialog({
		message:
			"メールの要約を止めますか？保存したメールは、保存日数が過ぎるまで残ります。",
		confirmLabel: "止める",
	});
	if (ok) await save({ enabled: false });
}

async function submit(e: SubmitEvent) {
	e.preventDefault();
	await save({
		digestCron: digestCron.trim(),
		urgentEnabled,
		retentionDays: Number(retentionDays),
	});
}

// Google の画面で Gmail の読み取りを許可する。戻り先は「連携サービス › 外部アカウント連携」。
async function connectGmail() {
	try {
		const res = await settingsApi.googleOAuthUrl({ gmail: true });
		if (res.url) window.location.href = res.url;
	} catch (e) {
		toastError(e);
	}
}

async function deleteAll() {
	const ok = await confirmDialog({
		message:
			"Yuuka に保存したメールと要約をすべて削除しますか？Gmail のメールは消えません。届いた通知の文面は、チャットと通知一覧に残ります。",
		danger: true,
		confirmLabel: "すべて削除",
	});
	if (!ok) return;
	try {
		const res = await mailApi.deleteAll();
		pushToast(res.message ?? "削除しました。", "success");
		await load();
	} catch (e) {
		toastError(e);
	}
}

$effect(() => {
	void load();
});
</script>

{#if view}
	<div class="card">
		<div class="column-header">
			<h3>
				<span class="material-symbols-outlined header-icon-symbol">mail</span>メールの要約
			</h3>
		</div>
		<p class="description-text">
			Gmail に届いたメールを数分おきに確認し、AI で分類・要約して、決まった時刻にまとめて知らせます。Gmail
			のメールは読み取るだけで、既読・ラベル・受信箱は変えません。
		</p>

		{#if view.settings.enabled}
			{#if notice}
				<div class="notice" class:warn={notice.tone === "warn"}>
					<Icon name={notice.tone === "warn" ? "warning" : "check_circle"} size={18} />
					<span>{notice.text}</span>
					{#if notice.relink}
						<Button variant="secondary" small onclick={connectGmail}>Google を連携し直す</Button>
					{/if}
				</div>
				{#if view.sync?.status === "active" && view.sync.lastError}
					<p class="description-text">{view.sync.lastError}</p>
				{/if}
			{/if}
			{#if !view.geminiReady}
				<div class="notice warn">
					<Icon name="warning" size={18} />
					<span>Gemini API キーが登録されていないため、要約できません。受信と保存は続けます。</span>
				</div>
			{/if}
			<dl class="facts">
				<div><dt>アカウント</dt><dd>{view.account?.email ?? "-"}</dd></div>
				<div><dt>次のまとめ</dt><dd>{view.nextDigestAt ?? "-"}</dd></div>
				<div>
					<dt>保存中のメール</dt>
					<dd>
						{statuses.length > 0
							? statuses.map((s) => `${s.label} ${s.count}`).join("・")
							: "まだありません"}
					</dd>
				</div>
				{#if view.deliveries.length > 0}
					<div>
						<dt>最近の通知</dt>
						<dd>
							{#each view.deliveries as d, i (i)}
								<span class="delivery">{d.sentAt ?? d.createdAt} {deliveryLabel(d.kind, d.status)}</span>
							{/each}
						</dd>
					</div>
				{/if}
			</dl>
			<div class="actions">
				<Button variant="secondary" disabled={saving} onclick={disable}>要約を止める</Button>
			</div>
		{:else if blocker}
			<p class="description-text">
				{#if blocker === "account"}
					この Bot で使える Google アカウントがありません。まだ連携していなければ下のボタンから連携し、連携済みなら
					Bot設定の「連携の利用許可」でこの Bot に使わせてください。
				{:else}
					{view.account?.email ?? "連携中の Google アカウント"} で、Gmail の読み取りを許可してください。許可しただけでは、メールの確認は始まりません。
				{/if}
			</p>
			<div class="actions">
				<Button variant="primary" onclick={connectGmail}>Google で Gmail の読み取りを許可</Button>
			</div>
		{:else}
			<p class="description-text">いまは無効です。</p>
			<div class="actions">
				<Button variant="primary" onclick={openConsent}>有効にする</Button>
			</div>
		{/if}
	</div>

	<div class="card spaced">
		<div class="column-header">
			<h3>
				<span class="material-symbols-outlined header-icon-symbol">schedule</span>報告と保存
			</h3>
		</div>
		<form class="mail-form" onsubmit={submit}>
			<div class="form-group">
				<CronField
					id="mail-digest-cron"
					label="まとめを送る時刻"
					placeholder="0 8,18 * * * (毎日8時と18時)"
					help="1時間以上の間隔で指定できます。"
					bind:value={digestCron}
				/>
			</div>
			<div class="form-group">
				<Checkbox bind:checked={urgentEnabled} label="急ぎと判断したメールはすぐ知らせる" />
				<p class="hint">AI の判断なので、急ぎのメールを見落とすことがあります。1時間に5件までです。</p>
			</div>
			<div class="form-group">
				<label for="mail-retention">メールを保存する日数</label>
				<input
					id="mail-retention"
					class="days"
					type="number"
					min="7"
					max="365"
					required
					bind:value={retentionDays}
				/>
				<p class="hint">過ぎたメールは Yuuka から自動で消えます。短くすると、過ぎた分がすぐ消えます。</p>
			</div>
			<div class="actions">
				<Button variant="primary" type="submit" disabled={saving || !digestCron.trim()}>保存</Button>
			</div>
		</form>
	</div>

	{#if Object.keys(view.counts).length > 0}
		<div class="card spaced">
			<div class="column-header">
				<h3>
					<span class="material-symbols-outlined header-icon-symbol">delete</span>保存したメールの削除
				</h3>
			</div>
			<p class="description-text">Yuuka に保存したメールと要約だけを消します。設定と除外ルールは残ります。</p>
			<div class="actions">
				<Button variant="danger" onclick={deleteAll}>すべて削除</Button>
			</div>
		</div>
	{/if}
{:else if failed}
	<div class="card">
		<p class="description-text">設定を読み込めませんでした。</p>
		<div class="actions"><Button variant="secondary" onclick={load}>もう一度読み込む</Button></div>
	</div>
{/if}

<Modal bind:open={consentOpen} title="メールの要約を有効にする">
	<ul class="consent">
		<li>
			<strong>メールの内容を Google の Gemini API に送ります。</strong>
			差出人・宛先・件名・本文・添付ファイルの名前を、あなたの API キーで送ります。
		</li>
		<li class="caution">
			<strong>無料枠の API キーでは使わないでください。</strong>
			無料枠では、送った内容が Google の製品の改善に使われ、人が読むことがあります。Google
			は、個人情報や機密情報を無料枠に送らないよう求めています。
		</li>
		<li>
			<strong>メールの本文を、このサーバーに暗号化せずに保存します。</strong>
			サーバーの運営者は、技術的には内容を見られます。保存日数を過ぎると自動で消えます。
		</li>
		<li>
			<strong>要約は通知先（DM・Web・端末）に届きます。</strong>
			届いた文面は、メールを消したあともチャットと通知一覧に残り、Google ドライブへのバックアップにも入ります。
		</li>
		<li>対象は、有効にしたあとに届くメールです。迷惑メールは扱いません。</li>
	</ul>
	<Checkbox bind:checked={consent} label="上の内容を確認し、同意します" />
	{#snippet footer()}
		<Button variant="secondary" onclick={() => (consentOpen = false)}>キャンセル</Button>
		<Button variant="primary" disabled={!consent || saving} onclick={enable}>有効にする</Button>
	{/snippet}
</Modal>

<style>
	.spaced {
		margin-top: 24px;
	}
	.notice {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin-top: 12px;
		font-size: 0.85rem;
		color: var(--text-secondary);
	}
	.notice.warn {
		color: var(--color-error);
	}
	.facts {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin: 16px 0 0;
		font-size: 0.85rem;
	}
	.facts > div {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 12px;
	}
	.facts dt {
		flex: 0 0 110px;
		color: var(--text-secondary);
	}
	.facts dd {
		flex: 1;
		min-width: 0;
		margin: 0;
		overflow-wrap: anywhere;
	}
	.delivery {
		display: block;
	}
	.mail-form {
		display: flex;
		flex-direction: column;
		gap: 12px;
		margin-top: 16px;
	}
	.days {
		max-width: 120px;
	}
	.hint {
		margin: 6px 0 0;
		font-size: 0.78rem;
		color: var(--text-secondary);
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: 8px;
		margin-top: 16px;
	}
	.consent {
		display: flex;
		flex-direction: column;
		gap: 10px;
		margin: 0 0 16px;
		padding-left: 20px;
		font-size: 0.88rem;
		line-height: 1.7;
	}
	.consent .caution strong {
		color: var(--color-error);
	}
</style>
