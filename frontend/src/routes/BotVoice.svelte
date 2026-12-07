<script lang="ts">
// ─────────────────────────────────────────────────────────────────────────
// 声（Bot設定 › このBot）。PWA・Android の音声チャットで、この Bot の返答を読み上げる声（Irodori-TTS の
// 話者条件）を作成・試聴・選択・削除する。声は Bot ごとに持ち、選んだ声を Bot と話す全員が聞く。
//
// 声はサーバーの音声生成（/api/client/tts/*・yuuka-tts.service）で作る。特徴の文章と声の番号から作るか、
// 声のサンプル（録音・音声ファイル）から作る。サンプルの音声そのものは保存せず、話者条件だけを保存する。
// 変更できるのは owner|Admin だけ（サーバーも同じ条件で確かめる）。
// ─────────────────────────────────────────────────────────────────────────
import { onDestroy } from "svelte";
import {
	SPEAKER_MODEL,
	type SpeakerCondition,
	type SpeakVoice,
	stateToBase64,
	voiceApi,
} from "$lib/api/services/voiceApi";
import type { BotVoice } from "$lib/api/types";
import { confirmDialog } from "$lib/components/ui";
import { activeBot } from "$lib/stores/activeBot";
import { currentUser } from "$lib/stores/session";
import { pushToast, toastError } from "$lib/stores/toast";
import {
	decodeSample,
	MAX_RECORDING_SECONDS,
	MIN_SAMPLE_SECONDS,
	playAudio,
	type Recording,
	startRecording,
	stopAudio,
	type VoiceSample,
} from "$lib/voiceSample";
import { type BotAttrView, isOwnerOrAdmin } from "./config/configTypes";
import { fetchBotAttr } from "./config/currentBot";

const DEFAULT_CAPTION = "落ち着いた、近い距離感の若い女性話者";
const DEFAULT_PREVIEW = "こんにちは。今日もよろしくお願いします。";
const NAME_MAX = 40;
const CAPTION_MAX = 200;

let bot = $state<BotAttrView | null>(null);
let loaded = $state(false);
let voices = $state<BotVoice[]>([]);
let ttsReady = $state(false);
let busy = $state(""); // 実行中の操作（ボタンの無効化と表示に使う）

const botId = $derived($activeBot?.id ?? "");
const canEdit = $derived(
	isOwnerOrAdmin(
		bot ?? undefined,
		$currentUser?.discordId ?? "",
		$currentUser?.role,
	),
);
const activeVoice = $derived(voices.find((v) => v.active));

// 作成フォーム
let mode = $state<"design" | "sample">("design");
let name = $state("");
let caption = $state(DEFAULT_CAPTION);
let voiceSeed = $state(0);
let previewText = $state(DEFAULT_PREVIEW);
let useAfterSave = $state(true);
let sample = $state<VoiceSample | null>(null);
let recording = $state<Recording | null>(null);
/** サンプルから作った、まだ保存していない話者条件。 */
let cloned = $state<{ speaker: SpeakerCondition; key: string } | null>(null);

$effect(() => {
	const id = botId;
	loaded = false;
	voices = [];
	void (async () => {
		const b = await fetchBotAttr(id);
		if (id !== ($activeBot?.id ?? "")) return;
		bot = b;
		if (
			b &&
			isOwnerOrAdmin(b, $currentUser?.discordId ?? "", $currentUser?.role)
		) {
			const [list, ready] = await Promise.all([
				voiceApi.list(id).catch((err) => {
					toastError(err, "声の一覧を読み込めませんでした。");
					return [] as BotVoice[];
				}),
				voiceApi.ttsAvailable(),
			]);
			if (id !== ($activeBot?.id ?? "")) return;
			voices = list;
			ttsReady = ready;
		}
		loaded = true;
	})();
});

onDestroy(() => {
	recording?.cancel();
	stopAudio();
});

async function run(label: string, task: () => Promise<void>, fallback: string) {
	if (busy) return;
	busy = label;
	try {
		await task();
	} catch (err) {
		toastError(err, fallback);
	} finally {
		busy = "";
	}
}

function preview(voice: SpeakVoice) {
	const text = previewText.trim() || DEFAULT_PREVIEW;
	return run(
		"preview",
		async () => playAudio(await voiceApi.speak(text, voice)),
		"試聴できませんでした。",
	);
}

function previewSaved(voice: BotVoice) {
	return run(
		`preview-${voice.id}`,
		async () => {
			const speaker = await voiceApi.speaker(botId, voice);
			const text = previewText.trim() || DEFAULT_PREVIEW;
			await playAudio(
				await voiceApi.speak(text, {
					kind: "clone",
					caption: voice.caption,
					key: `bot-voice-${voice.id}-${voice.createdAt}`,
					speaker,
				}),
			);
		},
		"試聴できませんでした。",
	);
}

function replace(updated: BotVoice) {
	voices = voices.map((v) =>
		v.id === updated.id
			? updated
			: updated.active
				? { ...v, active: false }
				: v,
	);
}

function select(voice: BotVoice, active: boolean) {
	return run(
		`select-${voice.id}`,
		async () => {
			replace(await voiceApi.update(botId, voice.id, { active }));
			pushToast(
				active
					? `「${voice.name}」で読み上げます。`
					: "既定の声で読み上げます。",
				"success",
			);
		},
		"変更できませんでした。",
	);
}

async function remove(voice: BotVoice) {
	const ok = await confirmDialog({
		message: `声「${voice.name}」を削除しますか？${voice.active ? "\nこの Bot は既定の声で読み上げるようになります。" : ""}`,
		danger: true,
		confirmLabel: "削除",
	});
	if (!ok) return;
	await run(
		`delete-${voice.id}`,
		async () => {
			await voiceApi.remove(botId, voice.id);
			voices = voices.filter((v) => v.id !== voice.id);
			pushToast("声を削除しました。", "success");
		},
		"削除できませんでした。",
	);
}

async function toggleRecording() {
	if (recording) {
		const current = recording;
		recording = null;
		await run(
			"record",
			async () => takeSample(await current.stop()),
			"録音できませんでした。",
		);
		return;
	}
	try {
		recording = await startRecording(() => {
			const current = recording;
			recording = null;
			if (current)
				void current
					.stop()
					.then(takeSample, (err) => toastError(err, "録音できませんでした。"));
		});
	} catch (err) {
		toastError(err, "録音できませんでした。");
	}
}

async function pickFile(event: Event) {
	const input = event.currentTarget as HTMLInputElement;
	const file = input.files?.[0];
	input.value = "";
	if (!file) return;
	await run(
		"file",
		async () => takeSample(await decodeSample(file)),
		"音声ファイルを読み込めませんでした。",
	);
}

function takeSample(s: VoiceSample) {
	cloned = null;
	if (s.seconds < MIN_SAMPLE_SECONDS) {
		sample = null;
		pushToast(
			`声のサンプルは ${MIN_SAMPLE_SECONDS} 秒以上にしてください。`,
			"error",
		);
		return;
	}
	sample = s;
}

function cloneSample() {
	const current = sample;
	if (!current) return Promise.resolve();
	return run(
		"clone",
		async () => {
			cloned = {
				speaker: await voiceApi.clone(current.audio),
				key: `bot-voice-draft-${crypto.randomUUID()}`,
			};
		},
		"声を作れませんでした。",
	);
}

function save() {
	const trimmed = name.trim();
	if (!trimmed) {
		pushToast("声の名前を入力してください。", "error");
		return;
	}
	return run(
		"save",
		async () => {
			let speaker: SpeakerCondition;
			let seconds = 0;
			if (mode === "design") {
				speaker = await voiceApi.design(caption.trim(), voiceSeed);
			} else {
				if (!cloned || !sample)
					throw new Error("先に声のサンプルから声を作ってください。");
				speaker = cloned.speaker;
				seconds = Math.round(sample.seconds * 10) / 10;
			}
			const created = await voiceApi.create(botId, {
				name: trimmed,
				caption: caption.trim(),
				source: mode,
				seconds,
				speakerModel: SPEAKER_MODEL,
				mask: speaker.mask,
				stateBase64: stateToBase64(speaker.state),
				active: useAfterSave,
			});
			voices = [
				...voices.map((v) => (created.active ? { ...v, active: false } : v)),
				created,
			];
			name = "";
			sample = null;
			cloned = null;
			pushToast(`声「${created.name}」を保存しました。`, "success");
		},
		"声を保存できませんでした。",
	);
}

const sourceLabel = (v: BotVoice) =>
	v.source === "sample" ? `声のサンプル（${v.seconds} 秒）から` : "特徴から";
</script>

<section class="tab-view settings-page">
	{#if !loaded}
		<p class="settings-page-note" aria-busy="true">設定を読み込んでいます…</p>
	{:else if !bot || !canEdit}
		<p class="settings-page-note">この設定は Bot のオーナーだけが変更できます。</p>
	{:else}
		<p class="settings-page-note">
			アプリ（PWA・Android）の音声チャットで、この Bot の返答を読み上げる声です。選んだ声は、この Bot と話す人全員に使われます。
			声を選んでいないときは既定の声（{DEFAULT_CAPTION}）で読み上げます。
		</p>

		<section class="config-card card">
			<div class="column-header">
				<h3><span class="material-symbols-outlined header-icon-symbol">record_voice_over</span>この Bot の声</h3>
			</div>
			<label class="field preview-text">
				<span>試聴する文</span>
				<input type="text" maxlength="200" bind:value={previewText} />
			</label>
			{#if voices.length === 0}
				<p class="muted">まだ声がありません。下の「声を作る」から作れます。</p>
			{:else}
				<ul class="voice-list">
					{#each voices as voice (voice.id)}
						<li class:active={voice.active}>
							<div class="voice-main">
								<strong>{voice.name}</strong>
								{#if voice.active}<span class="badge-active">使用中</span>{/if}
								{#if voice.speakerModel !== SPEAKER_MODEL}
									<span class="badge-stale" title="今の音声モデルとは別のモデルで作った声です">古いモデル</span>
								{/if}
								<div class="muted small">
									{sourceLabel(voice)}{voice.caption ? `・${voice.caption}` : ""}
								</div>
							</div>
							<div class="voice-actions">
								<button
									type="button"
									class="btn btn-secondary btn-sm"
									disabled={!!busy || !ttsReady}
									onclick={() => previewSaved(voice)}
								>{busy === `preview-${voice.id}` ? "生成中…" : "試聴"}</button>
								<button
									type="button"
									class="btn btn-secondary btn-sm"
									disabled={!!busy}
									onclick={() => select(voice, !voice.active)}
								>{voice.active ? "使うのをやめる" : "この声を使う"}</button>
								<button
									type="button"
									class="btn btn-danger btn-sm"
									disabled={!!busy}
									onclick={() => remove(voice)}
								>削除</button>
							</div>
						</li>
					{/each}
				</ul>
			{/if}
			{#if voices.length > 0 && !activeVoice}
				<p class="muted small">今は既定の声で読み上げています。</p>
			{/if}
		</section>

		<section class="config-card card">
			<div class="column-header">
				<h3><span class="material-symbols-outlined header-icon-symbol">add</span>声を作る</h3>
			</div>
			{#if !ttsReady}
				<p class="settings-page-note">
					サーバーでの音声生成（yuuka-tts.service と TTS_SERVER_URL）が使えないため、声を作れません。
				</p>
			{:else}
				<div class="mode-tabs" role="tablist">
					<button type="button" role="tab" aria-selected={mode === "design"} class:active={mode === "design"} onclick={() => (mode = "design")}>特徴から作る</button>
					<button type="button" role="tab" aria-selected={mode === "sample"} class:active={mode === "sample"} onclick={() => (mode = "sample")}>声のサンプルから作る</button>
				</div>

				<label class="field">
					<span>{mode === "design" ? "声の特徴" : "話し方の指定（任意）"}</span>
					<textarea rows="2" maxlength={CAPTION_MAX} bind:value={caption}></textarea>
				</label>

				{#if mode === "design"}
					<div class="row">
						<span class="muted small">声の番号: {voiceSeed}</span>
						<button type="button" class="btn btn-secondary btn-sm" disabled={!!busy} onclick={() => voiceSeed++}>別の声にする</button>
						<button
							type="button"
							class="btn btn-secondary btn-sm"
							disabled={!!busy || !caption.trim()}
							onclick={() => preview({ kind: "design", caption: caption.trim(), voiceSeed })}
						>{busy === "preview" ? "生成中…" : "試聴"}</button>
					</div>
				{:else}
					<p class="muted small">
						{MIN_SAMPLE_SECONDS}〜{MAX_RECORDING_SECONDS} 秒ほど、はっきり話した声を録音するか、音声ファイルを選んでください。サンプルの音声そのものは保存しません。
					</p>
					<div class="row">
						<button type="button" class="btn btn-secondary btn-sm" disabled={!!busy} onclick={toggleRecording}>
							{recording ? "録音を止める" : "録音する"}
						</button>
						<label class="btn btn-secondary btn-sm file-button">
							音声ファイルを選ぶ
							<input type="file" accept="audio/*" onchange={pickFile} disabled={!!busy || !!recording} />
						</label>
						{#if sample}<span class="muted small">サンプル {sample.seconds.toFixed(1)} 秒</span>{/if}
					</div>
					<div class="row">
						<button type="button" class="btn btn-secondary btn-sm" disabled={!!busy || !sample || !!recording} onclick={cloneSample}>
							{busy === "clone" ? "作成中…" : cloned ? "作り直す" : "声を作る"}
						</button>
						<button
							type="button"
							class="btn btn-secondary btn-sm"
							disabled={!!busy || !cloned}
							onclick={() => cloned && preview({ kind: "clone", caption: caption.trim(), key: cloned.key, speaker: cloned.speaker })}
						>{busy === "preview" ? "生成中…" : "試聴"}</button>
					</div>
				{/if}

				<div class="row save-row">
					<input type="text" placeholder="声の名前（例: ゆうか）" maxlength={NAME_MAX} bind:value={name} aria-label="声の名前" />
					<label class="check"><input type="checkbox" bind:checked={useAfterSave} />保存したらこの声を使う</label>
					<button
						type="button"
						class="btn btn-primary btn-sm"
						disabled={!!busy || !name.trim() || (mode === "design" ? !caption.trim() : !cloned)}
						onclick={save}
					>{busy === "save" ? "保存中…" : "保存"}</button>
				</div>
			{/if}
		</section>
	{/if}
</section>

<style>
	.voice-list {
		list-style: none;
		margin: 12px 0 0;
		padding: 0;
		display: grid;
		gap: 8px;
	}
	.voice-list li {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 12px;
		align-items: center;
		justify-content: space-between;
		padding: 10px 12px;
		border: 1px solid var(--color-border, rgba(127, 127, 127, 0.3));
		border-radius: 8px;
	}
	.voice-list li.active {
		border-color: var(--color-primary);
	}
	.voice-actions,
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		align-items: center;
	}
	.row {
		margin-top: 10px;
	}
	.save-row input[type="text"] {
		flex: 1 1 200px;
	}
	.badge-active,
	.badge-stale {
		margin-left: 6px;
		font-size: 11px;
		padding: 1px 6px;
		border-radius: 999px;
	}
	.badge-active {
		color: var(--color-primary);
		border: 1px solid var(--color-primary);
	}
	.badge-stale {
		border: 1px solid currentColor;
		opacity: 0.7;
	}
	.field {
		display: grid;
		gap: 4px;
		margin-top: 12px;
	}
	.field textarea,
	.field input {
		width: 100%;
	}
	.muted {
		opacity: 0.75;
	}
	.small {
		font-size: 12px;
	}
	.mode-tabs {
		display: flex;
		gap: 4px;
		margin-top: 12px;
		border-bottom: 1px solid var(--color-border, rgba(127, 127, 127, 0.3));
	}
	.mode-tabs button {
		padding: 6px 12px;
		border: 0;
		border-bottom: 2px solid transparent;
		margin-bottom: -1px;
		background: transparent;
		color: inherit;
		font: inherit;
		cursor: pointer;
	}
	.mode-tabs button.active {
		border-bottom-color: var(--color-primary);
		color: var(--color-primary);
	}
	.file-button {
		position: relative;
		overflow: hidden;
	}
	.file-button input {
		position: absolute;
		inset: 0;
		opacity: 0;
		cursor: pointer;
	}
	.check {
		display: inline-flex;
		gap: 4px;
		align-items: center;
	}
</style>
