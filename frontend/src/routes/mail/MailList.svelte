<script lang="ts">
import { onDestroy } from "svelte";
import { asyncState } from "$lib/asyncState";
// 受信したメールと要約の一覧。開くと本文（文字だけ）と要約の詳細を出す。

import { mailApi } from "$lib/api/services";
import type { MailDetail, MailStatus, MailSummary } from "$lib/api/types";
import { Badge, Button, EmptyState, Modal, Select } from "$lib/components/ui";
import { pushToast, toastError } from "$lib/stores/toast";
import { categoryLabel, STATUS_LABELS } from "./mailUtils";

const FILTER_OPTIONS: { value: MailStatus | ""; label: string }[] = [
	{ value: "", label: "すべて" },
	...(Object.entries(STATUS_LABELS) as [MailStatus, string][]).map(
		([value, label]) => ({ value, label }),
	),
];

let filter = $state<MailStatus | "">("");
let mails = $state<MailSummary[]>([]);
let hasMore = $state(false);
let loading = $state(true);
let detail = $state<MailDetail | null>(null);
let detailOpen = $state(false);
let busy = $state(false);

const request = asyncState((value) => {
	loading = value;
});
const detailRequest = asyncState();
onDestroy(() => {
	request.cancel();
	detailRequest.cancel();
});

async function load(status: MailStatus | "", before?: number) {
	await request.run(
		() => mailApi.messages({ status: status || undefined, before }),
		(res) => {
			mails = before ? [...mails, ...res.messages] : res.messages;
			hasMore = res.hasMore;
		},
		(e) => toastError(e),
	);
}

async function open(mail: MailSummary) {
	await detailRequest.run(
		() => mailApi.message(mail.id),
		(res) => {
			detail = res.mail;
			detailOpen = true;
		},
		(e) => toastError(e),
	);
}

const canReprocess = $derived(
	detail != null && ["skipped", "review", "done"].includes(detail.status),
);

async function reprocess() {
	if (!detail) return;
	busy = true;
	try {
		const res = await mailApi.reprocess(detail.id);
		pushToast(res.message ?? "もう一度処理します。", "success");
		detailOpen = false;
		await load(filter);
	} catch (e) {
		toastError(e);
	} finally {
		busy = false;
	}
}

function sender(mail: MailSummary): string {
	if (!mail.senderAddress) return mail.senderName ?? "差出人不明";
	return mail.senderName
		? `${mail.senderName} <${mail.senderAddress}>`
		: mail.senderAddress;
}

$effect(() => {
	void load(filter);
});
</script>

<div class="card">
	<div class="head">
		<h3>
			<span class="material-symbols-outlined header-icon-symbol">inbox</span>受信したメール
		</h3>
		<div class="filter">
			<Select id="mail-filter" ariaLabel="状態で絞り込む" options={FILTER_OPTIONS} bind:value={filter} />
		</div>
	</div>
	{#each mails as mail (mail.id)}
		<button type="button" class="mail" onclick={() => open(mail)}>
			<span class="line">
				<Badge>{STATUS_LABELS[mail.status]}</Badge>
				{#if mail.urgent}<Badge tone="status-pending">急ぎ</Badge>{/if}
				{#if mail.category}<span class="muted">{categoryLabel(mail.category)}</span>{/if}
				<span class="muted">{mail.receivedAt ?? ""}</span>
			</span>
			<strong>{mail.subject || "（件名なし）"}</strong>
			<span class="muted">{sender(mail)}</span>
			{#if mail.summary}
				<span>{mail.summary}</span>
			{:else if mail.skipReason}
				<span class="muted">{mail.skipReason}</span>
			{:else if mail.lastError}
				<span class="muted">{mail.lastError}</span>
			{/if}
		</button>
	{:else}
		{#if !loading}
			<EmptyState icon="inbox" message="メールはまだありません。" />
		{/if}
	{/each}
	{#if hasMore}
		<div class="more">
			<Button
				variant="secondary"
				disabled={loading}
				onclick={() => load(filter, mails.at(-1)?.id)}>もっと見る</Button
			>
		</div>
	{/if}
</div>

<Modal bind:open={detailOpen} wide title={detail?.subject || "（件名なし）"}>
	{#if detail}
		<p class="muted">{sender(detail)}・{detail.receivedAt ?? ""}</p>
		{#if detail.analysis}
			<h4>要約（AI）</h4>
			<p>{detail.analysis.summary}</p>
			{#if detail.analysis.urgent_reason}
				<p>急ぎと判断した理由: {detail.analysis.urgent_reason}</p>
			{/if}
			<ul>
				{#each detail.analysis.items as item, i (i)}
					<li>
						{categoryLabel(item.category)}: {item.summary}
						{#if item.request}<br />求められていること: {item.request}{/if}
						{#if item.due}<br />期限・日時: {item.due}{#if item.due_quote}（本文「{item.due_quote}」）{/if}{/if}
					</li>
				{/each}
				{#each detail.analysis.uncertainties as text, i (i)}
					<li>はっきりしないこと: {text}</li>
				{/each}
			</ul>
		{/if}
		{#if detail.skipReason}<p>{detail.skipReason}したため、要約していません。</p>{/if}
		{#if detail.lastError}<p>直前の失敗: {detail.lastError}</p>{/if}
		{#if detail.attachments.length > 0}
			<h4>添付ファイル</h4>
			<ul>
				{#each detail.attachments as a, i (i)}<li>{a.name}</li>{/each}
			</ul>
			<p class="muted">添付の中身は取得していません。</p>
		{/if}
		<h4>本文</h4>
		{#if detail.bodyText}
			<div class="body">{detail.bodyText}</div>
			{#if detail.bodyTruncated}<p class="muted">長いため、途中までを保存しています。</p>{/if}
		{:else}
			<p class="muted">まだ取得していないか、本文に文字がありません。</p>
		{/if}
	{/if}
	{#snippet footer()}
		{#if detail?.gmailUrl}
			<a class="btn btn-secondary" href={detail.gmailUrl} target="_blank" rel="noopener noreferrer"
				>Gmail で開く</a
			>
		{/if}
		{#if canReprocess}
			<Button variant="secondary" disabled={busy} onclick={reprocess}
				>{detail?.status === "skipped" ? "除外をやめて要約する" : "もう一度要約する"}</Button
			>
		{/if}
		<Button variant="primary" onclick={() => (detailOpen = false)}>閉じる</Button>
	{/snippet}
</Modal>

<style>
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}
	.filter {
		flex: 0 0 160px;
	}
	.mail {
		display: flex;
		flex-direction: column;
		gap: 4px;
		width: 100%;
		padding: 12px 0;
		border: 0;
		border-bottom: 1px solid var(--border-divider);
		background: none;
		color: var(--text-primary);
		font: inherit;
		text-align: left;
		overflow-wrap: anywhere;
		cursor: pointer;
	}
	.mail:last-child {
		border-bottom: 0;
	}
	.mail:hover strong {
		text-decoration: underline;
	}
	.line {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px 8px;
	}
	.muted {
		font-size: 0.8rem;
		color: var(--text-secondary);
	}
	.more {
		display: flex;
		justify-content: center;
		margin-top: 16px;
	}
	h4 {
		margin: 16px 0 6px;
		font-size: 0.85rem;
	}
	.body {
		max-height: 40vh;
		overflow: auto;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		font-size: 0.88rem;
		line-height: 1.7;
	}
</style>
