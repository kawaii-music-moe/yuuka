<script lang="ts">
import { onDestroy } from "svelte";
import { asyncState } from "$lib/asyncState";
// 除外ルールの登録・編集・下見と一覧。優先順位の小さい順に見て、最初に一致したルールを使う。

import { mailApi } from "$lib/api/services";
import type {
	MailCondition,
	MailRule,
	MailRuleInput,
	MailRulePreviewResponse,
} from "$lib/api/types";
import {
	Button,
	confirmDialog,
	EmptyState,
	Icon,
	Select,
} from "$lib/components/ui";
import { pushToast, toastError } from "$lib/stores/toast";
import { describeCondition, FIELD_OPTIONS, opOptions } from "./mailUtils";

const EFFECT_OPTIONS: { value: MailRule["effect"]; label: string }[] = [
	{ value: "skip_ai", label: "要約しない（除外）" },
	{ value: "process", label: "必ず要約する" },
];
const MATCH_OPTIONS: { value: MailRule["match_type"]; label: string }[] = [
	{ value: "all", label: "すべての条件に合う" },
	{ value: "any", label: "どれかの条件に合う" },
];

function newCondition(): MailCondition {
	return { field: "from", op: "domain", value: "" };
}

let rules = $state<MailRule[]>([]);
let editingId = $state<number | null>(null);
let editingEnabled = $state(true);
let name = $state("");
let ruleEffect = $state<MailRule["effect"]>("skip_ai");
let matchType = $state<MailRule["match_type"]>("all");
let priority = $state(100);
let conditions = $state<MailCondition[]>([newCondition()]);
let preview = $state<MailRulePreviewResponse | null>(null);
let busy = $state(false);
let formEl: HTMLFormElement | undefined = $state();

const incomplete = $derived(
	!name.trim() || conditions.some((c) => !c.value.trim()),
);

const request = asyncState();
onDestroy(() => request.cancel());

async function load() {
	await request.run(
		() => mailApi.rules(),
		(res) => {
			rules = res.rules ?? [];
		},
		(e) => toastError(e),
	);
}

function resetForm() {
	editingId = null;
	editingEnabled = true;
	name = "";
	ruleEffect = "skip_ai";
	matchType = "all";
	priority = 100;
	conditions = [newCondition()];
	preview = null;
}

function edit(rule: MailRule) {
	editingId = rule.id;
	editingEnabled = rule.enabled;
	name = rule.name;
	ruleEffect = rule.effect;
	matchType = rule.match_type;
	priority = rule.priority;
	conditions = rule.conditions.map((c) => ({ ...c }));
	preview = null;
	formEl?.scrollIntoView({ behavior: "smooth", block: "start" });
}

// 項目を変えて、その比べ方が使えなくなったら、使えるものに直す。
function fixOp(c: MailCondition) {
	const ops = opOptions(c.field).map((o) => o.value);
	if (!ops.includes(c.op)) c.op = ops[0];
}

function input(): MailRuleInput {
	return {
		name: name.trim(),
		enabled: editingEnabled,
		priority: Number(priority),
		effect: ruleEffect,
		match_type: matchType,
		conditions: conditions.map((c) => ({ ...c, value: c.value.trim() })),
	};
}

async function run(task: () => Promise<void>) {
	busy = true;
	try {
		await task();
	} catch (e) {
		toastError(e);
	} finally {
		busy = false;
	}
}

function showPreview() {
	return run(async () => {
		preview = await mailApi.previewRule(input());
	});
}

function submit(e: SubmitEvent) {
	e.preventDefault();
	return run(async () => {
		const res = await mailApi.saveRule(editingId, input());
		pushToast(res.message ?? "保存しました。", "success");
		resetForm();
		await load();
	});
}

function toggle(rule: MailRule) {
	return run(async () => {
		const { id, version: _version, ...rest } = rule;
		await mailApi.saveRule(id, { ...rest, enabled: !rule.enabled });
		if (editingId === id) editingEnabled = !rule.enabled;
		await load();
	});
}

async function remove(rule: MailRule) {
	const ok = await confirmDialog({
		message: `ルール「${rule.name}」を削除しますか？除外済みのメールはそのまま残ります。`,
		danger: true,
		confirmLabel: "削除",
	});
	if (!ok) return;
	await run(async () => {
		await mailApi.deleteRule(rule.id);
		if (editingId === rule.id) resetForm();
		await load();
	});
}

$effect(() => {
	void load();
});
</script>

<div class="card">
	<div class="column-header">
		<h3>
			<span class="material-symbols-outlined header-icon-symbol">filter_alt</span>{editingId == null
				? "ルールの登録"
				: "ルールの編集"}
		</h3>
	</div>
	<p class="description-text">
		除外したメールは AI に送らず、報告にも載せません。Yuuka には残るので、「メール」からあとで要約できます。Gmail
		のフィルターは変わりません。
	</p>
	<form class="rule-form" bind:this={formEl} onsubmit={submit}>
		<div class="form-group">
			<label for="mail-rule-name">名前</label>
			<input
				id="mail-rule-name"
				type="text"
				autocomplete="off"
				maxlength="60"
				placeholder="例: 通販のお知らせ"
				bind:value={name}
			/>
		</div>
		<div class="row">
			<div class="form-group grow">
				<label for="mail-rule-effect">一致したメールの扱い</label>
				<Select id="mail-rule-effect" options={EFFECT_OPTIONS} bind:value={ruleEffect} />
			</div>
			<div class="form-group grow">
				<label for="mail-rule-match">一致の条件</label>
				<Select id="mail-rule-match" options={MATCH_OPTIONS} bind:value={matchType} />
			</div>
			<div class="form-group">
				<label for="mail-rule-priority">優先順位（小さい順）</label>
				<input
					id="mail-rule-priority"
					class="priority"
					type="number"
					min="0"
					max="10000"
					required
					bind:value={priority}
				/>
			</div>
		</div>
		{#each conditions as c, i (c)}
			<div class="row condition">
				<div class="grow">
					<Select
						id="mail-rule-field-{i}"
						ariaLabel="条件{i + 1}の項目"
						options={FIELD_OPTIONS}
						bind:value={c.field}
						onchange={() => fixOp(c)}
					/>
				</div>
				<div class="grow">
					<Select
						id="mail-rule-op-{i}"
						ariaLabel="条件{i + 1}の比べ方"
						options={opOptions(c.field)}
						bind:value={c.op}
					/>
				</div>
				<input
					class="value"
					type="text"
					autocomplete="off"
					maxlength="200"
					aria-label="条件{i + 1}の値"
					placeholder={c.op === "domain" ? "example.com" : ""}
					bind:value={c.value}
				/>
				<button
					type="button"
					class="icon-plain danger"
					aria-label="条件{i + 1}を削除"
					title="条件を削除"
					disabled={conditions.length === 1}
					onclick={() => (conditions = conditions.filter((other) => other !== c))}
				>
					<Icon name="delete" />
				</button>
			</div>
		{/each}
		<div>
			<Button
				variant="secondary"
				small
				disabled={conditions.length >= 20}
				onclick={() => (conditions = [...conditions, newCondition()])}>条件を追加</Button
			>
		</div>
		{#if preview}
			<div class="preview" role="status">
				<p>
					保存中の新しいメール {preview.checked} 件のうち、{preview.matched} 件に一致します。ほかのルールとの優先順位は考えていません。
				</p>
				<ul>
					{#each preview.samples as s (s.id)}
						<li>{s.subject || "（件名なし）"} <span>{s.senderAddress ?? ""}</span></li>
					{/each}
				</ul>
			</div>
		{/if}
		<div class="actions">
			{#if editingId != null}
				<Button variant="secondary" onclick={resetForm}>キャンセル</Button>
			{/if}
			<Button variant="secondary" disabled={busy || incomplete} onclick={showPreview}
				>一致するメールを確かめる</Button
			>
			<Button variant="primary" type="submit" disabled={busy || incomplete}>保存</Button>
		</div>
	</form>
</div>

<div class="card spaced">
	<div class="column-header">
		<h3>
			<span class="material-symbols-outlined header-icon-symbol">list</span>登録済みのルール
		</h3>
	</div>
	{#each rules as rule (rule.id)}
		<div class="card-item glass rule" class:editing={editingId === rule.id}>
			<div class="rule-body">
				<strong>{rule.name}</strong>
				<div class="meta">
					{rule.effect === "skip_ai" ? "除外" : "必ず要約"}・優先順位 {rule.priority}・{rule.conditions
						.map(describeCondition)
						.join(rule.match_type === "all" ? " かつ " : " または ")}
				</div>
			</div>
			<div class="entry-actions">
				<button
					type="button"
					class="icon-plain"
					aria-label="「{rule.name}」を編集"
					title="編集"
					onclick={() => edit(rule)}
				>
					<Icon name="edit" />
				</button>
				<button
					type="button"
					class="btn-mini"
					class:is-on={rule.enabled}
					aria-pressed={rule.enabled}
					title={rule.enabled ? "クリックで無効にする" : "クリックで有効にする"}
					disabled={busy}
					onclick={() => toggle(rule)}
				>
					{rule.enabled ? "有効" : "無効"}
				</button>
				<button
					type="button"
					class="icon-plain danger"
					aria-label="「{rule.name}」を削除"
					title="削除"
					onclick={() => remove(rule)}
				>
					<Icon name="delete" />
				</button>
			</div>
		</div>
	{:else}
		<EmptyState icon="filter_alt" message="ルールはまだありません。すべてのメールを要約します。" />
	{/each}
</div>

<style>
	.spaced {
		margin-top: 24px;
	}
	.rule-form {
		display: flex;
		flex-direction: column;
		gap: 12px;
		margin-top: 16px;
		scroll-margin-top: 80px;
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px;
	}
	.row .form-group {
		margin-bottom: 0;
	}
	.grow {
		flex: 1 1 160px;
		min-width: 0;
	}
	.priority {
		max-width: 140px;
	}
	.value {
		flex: 2 1 200px;
		min-width: 0;
	}
	.preview {
		font-size: 0.82rem;
		color: var(--text-secondary);
	}
	.preview p {
		margin: 0;
	}
	.preview ul {
		margin: 6px 0 0;
		padding-left: 20px;
		overflow-wrap: anywhere;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: 8px;
	}
	.rule {
		display: flex;
		flex-direction: row;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		margin: 0;
	}
	.rule:last-child {
		border-bottom: none;
	}
	.rule.editing {
		outline: 1px solid var(--color-primary);
	}
	.rule-body {
		flex: 1;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	.meta {
		margin-top: 4px;
		font-size: 0.78rem;
		color: var(--text-secondary);
	}
</style>
