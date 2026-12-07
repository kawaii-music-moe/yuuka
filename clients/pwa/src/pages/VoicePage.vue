<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { agentGateway, type ChatMessage } from "@/api";
import AppIcon from "@/components/AppIcon.vue";
import MarkdownContent from "@/components/MarkdownContent.vue";
import UiButton from "@/components/UiButton.vue";
import VoiceEngineNotice from "@/components/voice/VoiceEngineNotice.vue";
import { describeChatError, SLOW_REPLY_HINT_MS } from "@/utils/chatReply";
import { describeCurrentVoice, describeEngine } from "@/voice/engineStatus";
import {
	DEFAULT_CAPTION,
	loadVoicePreferences,
	SPEEDS,
	saveVoicePreference,
} from "@/voice/preferences";
import { speechSentences } from "@/voice/replyText";
import type { ReplySpeaker, SpeechStats } from "@/voice/speaker";
import { listenOnce, speechInputAvailable } from "@/voice/speechInput";
import type { VoiceSpec } from "@/voice/tts/protocol";
import { useVoiceEngine } from "@/voice/useVoiceEngine";
import { type AgentVoice, loadAgentVoice } from "@/voice/voiceStore";

// チャットを音声だけで使う画面。話す → 送信 → 返答を読み上げる、を 1 往復とし、
// ハンズフリーなら読み終えたら次の発話を聞き始める。チャットの履歴はチャット画面と共通。
type Phase = "idle" | "listening" | "thinking" | "speaking";

const PREVIEW_TEXT = "こんにちは。この声で読み上げますね。";

// この端末に保存する設定（変更を確定したときに保存する）。
const preferences = loadVoicePreferences();
const handsFree = ref(preferences.handsFree);
const speed = ref(preferences.speed);
const useServer = ref(preferences.useServer);

// 会話
const phase = ref<Phase>("idle");
const heard = ref("");
const reply = ref<ChatMessage>();
const typed = ref("");
const error = ref("");
const slow = ref(false);
const stats = ref<SpeechStats>();
const canListen = speechInputAvailable();

// 声（Bot ごと。管理画面の Bot設定 › 声 で作って選ぶ）
const agentVoice = ref<AgentVoice>();
const voiceError = ref("");
const previewing = ref(false);

/** 今の声。エージェントに声が選ばれていなければ（読み込めなければ）、特徴から作る既定の声にする。 */
function voiceSpec(): VoiceSpec {
	const current = agentVoice.value;
	// key はサーバーでの生成が話者条件を覚えておくため（同じ声なら毎回送らない）。
	if (current)
		return {
			kind: "clone",
			caption: current.voice.caption,
			state: current.speaker.state,
			mask: current.speaker.mask,
			key: `bot-voice-${current.voice.id}-${current.voice.createdAt}`,
		};
	return { kind: "design", caption: DEFAULT_CAPTION, voiceSeed: 0 };
}

const {
	status: engine,
	serverAvailable,
	canUseIrodori,
	speaker: currentSpeaker,
	warmUp,
	prepareModel,
	check: checkEngine,
	clearStoredModel,
	unlockAudio,
} = useVoiceEngine({ voice: voiceSpec, speed, useServer });

/** 最後に読み上げを始めた仕組み（止めるため）。 */
let speaker: ReplySpeaker | undefined;
let listening: AbortController | undefined;
let waiting: AbortController | undefined;
let unmounted = false;

const engineText = computed(() => describeEngine(engine.value));
const phaseText = computed(
	() =>
		({
			idle: canListen
				? "マイクを押して話しかけてください"
				: "下の欄に入力して送信してください",
			listening: "聞いています…（もう一度押すと送ります）",
			thinking: "考えています…",
			speaking: "話しています（押すと止めて、次を聞きます）",
		})[phase.value],
);
const micIcon = computed(() =>
	phase.value === "speaking"
		? "stop"
		: phase.value === "thinking"
			? "more_horiz"
			: "mic",
);
/** マイクの下に出す「今の声」。 */
const currentVoiceLabel = computed(() =>
	describeCurrentVoice(
		engine.value,
		agentVoice.value?.voice.name ?? "既定の声",
		serverAvailable.value,
	),
);
const canPreview = computed(
	() => canUseIrodori.value && !previewing.value && phase.value === "idle",
);

const describeError = (cause: unknown) =>
	describeChatError(cause, {
		timeout:
			"エージェントの応答を待ちきれませんでした。チャット画面で履歴を確認してください。",
		detail: true,
	});

/** 聞き取った（入力した）文を送り、返答を読み上げる。 */
async function exchange(text: string) {
	heard.value = text;
	reply.value = undefined;
	phase.value = "thinking";
	slow.value = false;
	waiting = new AbortController();
	const message = await agentGateway.sendChatMessage(text, [], {
		signal: waiting.signal,
		onTick: ({ elapsedMs }) => {
			slow.value = elapsedMs >= SLOW_REPLY_HINT_MS;
		},
	});
	if (unmounted) return;
	reply.value = message;
	speaker = currentSpeaker();
	if (!speaker) {
		phase.value = "idle";
		return;
	}
	phase.value = "speaking";
	const result = await speaker.speak(speechSentences(message.content));
	if (result) stats.value = result;
}

/** 1 往復（聞く → 送る → 読み上げる）。ハンズフリーなら続けて次を聞く。 */
async function turn() {
	error.value = "";
	try {
		for (;;) {
			phase.value = "listening";
			heard.value = "";
			listening = new AbortController();
			const text = await listenOnce({
				signal: listening.signal,
				onInterim: (t) => {
					heard.value = t;
				},
			});
			listening = undefined;
			if (unmounted || phase.value !== "listening") return;
			if (!text) {
				phase.value = "idle";
				return;
			}
			await exchange(text);
			// 読み上げ中に止められた（別の往復が始まった）ら、この往復はここで終える。
			if (unmounted || (phase.value as Phase) !== "speaking") return;
			phase.value = "idle";
			if (!handsFree.value) return;
		}
	} catch (cause) {
		if (unmounted || waiting?.signal.aborted) return;
		error.value = describeError(cause);
		phase.value = "idle";
	}
}

async function onMic() {
	await unlockAudio();
	switch (phase.value) {
		case "listening":
			listening?.abort();
			return;
		case "thinking":
			return;
		case "speaking":
			speaker?.stop();
			phase.value = "idle";
			if (canListen) void turn();
			return;
		case "idle":
			if (canListen) void turn();
	}
}

async function sendTyped() {
	const text = typed.value.trim();
	if (!text || phase.value === "thinking" || phase.value === "listening")
		return;
	await unlockAudio();
	speaker?.stop();
	typed.value = "";
	error.value = "";
	try {
		await exchange(text);
		if (!unmounted && phase.value === "speaking") phase.value = "idle";
	} catch (cause) {
		if (unmounted) return;
		error.value = describeError(cause);
		phase.value = "idle";
	}
}

function saveSpeed() {
	saveVoicePreference("speed", speed.value);
}
function saveHandsFree() {
	saveVoicePreference("handsFree", handsFree.value);
}
async function saveUseServer() {
	saveVoicePreference("useServer", useServer.value);
	speaker?.stop();
	await checkEngine();
}
async function clearModel() {
	speaker?.stop();
	await clearStoredModel();
}

/** 選択中エージェントの声を読み込む（端末のキャッシュか、無ければサーバーから）。 */
async function loadVoice() {
	voiceError.value = "";
	try {
		agentVoice.value = await loadAgentVoice();
	} catch (cause) {
		agentVoice.value = undefined;
		voiceError.value =
			cause instanceof Error
				? `エージェントの声を読み込めませんでした（既定の声で読みます）: ${cause.message}`
				: "エージェントの声を読み込めませんでした（既定の声で読みます）。";
	}
	warmUp();
}

/** 今の声で短い文を読む。 */
async function preview() {
	if (phase.value !== "idle" || previewing.value) return;
	await unlockAudio();
	previewing.value = true;
	error.value = "";
	try {
		speaker = currentSpeaker();
		await speaker?.speak([PREVIEW_TEXT]);
	} catch (cause) {
		error.value = describeError(cause);
	} finally {
		previewing.value = false;
	}
}

onMounted(() => {
	void loadVoice();
	checkEngine().catch((cause) => {
		engine.value = { kind: "none", reason: describeError(cause) };
	});
});
onBeforeUnmount(() => {
	unmounted = true;
	listening?.abort();
	waiting?.abort();
	speaker?.stop();
});
</script>

<template>
  <section class="voice-page">
    <div class="voice-intro"><RouterLink to="/chat" class="text-link">チャットの履歴</RouterLink></div>

    <!-- 読み上げの準備（Irodori-TTS の声で読めないときだけ目立たせる） -->
    <VoiceEngineNotice v-if="!canUseIrodori" :status="engine" @prepare="prepareModel" />

    <!-- 会話 -->
    <div class="stage">
      <button class="mic" :class="phase" type="button" :disabled="phase === 'thinking' || (!canListen && phase !== 'speaking')" :aria-label="phaseText" @click="onMic">
        <AppIcon :name="micIcon" />
      </button>
      <p class="phase-text" role="status">{{ phaseText }}</p>
      <p v-if="phase === 'thinking' && slow" class="slow-hint" role="status">（時間がかかっています。しばらくお待ちください）</p>
      <p class="voice-line muted"><AppIcon name="record_voice_over" />{{ currentVoiceLabel }}</p>
      <label class="toggle"><input v-model="handsFree" type="checkbox" @change="saveHandsFree" /><span>ハンズフリー</span></label>
      <p v-if="error" class="error">{{ error }}</p>
    </div>

    <form v-if="!canListen" class="typed" @submit.prevent="sendTyped">
      <p class="muted">このブラウザは音声入力に対応していません。文字で送ると、返答を読み上げます。</p>
      <div class="typed-row">
        <input v-model="typed" type="text" placeholder="メッセージ" />
        <UiButton type="submit" icon="send" :disabled="!typed.trim() || phase === 'thinking'">送信</UiButton>
      </div>
    </form>

    <div v-if="heard || reply" class="exchange">
      <div v-if="heard" class="bubble user"><span class="who">あなた</span><p>{{ heard }}</p></div>
      <div v-if="reply" class="bubble agent"><span class="who">エージェント</span><MarkdownContent :source="reply.content" /></div>
    </div>

    <!-- 声（エージェントごと。作る・選ぶのは管理画面） -->
    <section v-if="engine.kind !== 'browser' && engine.kind !== 'none'" class="panel surface">
      <h2 class="section-title">声</h2>
      <div class="voice active">
        <div class="voice-head">
          <span class="voice-name">{{ agentVoice?.voice.name ?? '既定の声' }}</span>
          <span class="muted">{{ agentVoice ? (agentVoice.voice.source === 'sample' ? `${agentVoice.voice.seconds} 秒のサンプルから` : '特徴から作った声') : DEFAULT_CAPTION }}</span>
        </div>
        <div class="row">
          <UiButton variant="secondary" icon="play_arrow" :disabled="!canPreview" @click="preview">試しに聞く</UiButton>
        </div>
      </div>
      <p class="muted note">声はエージェントごとに決まっています。声を作る・変えるのは管理画面の「Bot設定 › 声」です（Bot のオーナーだけ）。</p>
      <p v-if="voiceError" class="error">{{ voiceError }}</p>
    </section>

    <!-- 読み上げの設定 -->
    <section class="panel surface">
      <h2 class="section-title">読み上げの設定</h2>
      <label class="field">
        <span>話す速さ</span>
        <select v-model.number="speed" @change="saveSpeed">
          <option v-for="s in SPEEDS" :key="s.value" :value="s.value">{{ s.label }}</option>
        </select>
      </label>
      <details class="more">
        <summary><AppIcon name="tune" />詳しい情報</summary>
        <div class="details-body">
          <p v-if="engineText" class="muted">{{ engineText }}</p>
          <label v-if="serverAvailable" class="toggle"><input v-model="useServer" type="checkbox" @change="saveUseServer" /><span>この端末の GPU を使わず、サーバーで声を作る</span></label>
          <p v-if="stats" class="muted">前回の読み上げ: 最初の音まで {{ (stats.firstAudioMs / 1000).toFixed(1) }} 秒・途切れ {{ (stats.stallMs / 1000).toFixed(1) }} 秒・音声 {{ stats.audioSec.toFixed(1) }} 秒</p>
          <div v-if="engine.kind === 'ready'" class="row"><UiButton variant="text" icon="delete" @click="clearModel">この端末に保存した音声モデルを削除</UiButton></div>
        </div>
      </details>
    </section>
  </section>
</template>

<style scoped>
.voice-page { max-width: 720px; margin: 0 auto; display: flex; flex-direction: column; gap: 16px; }
.voice-intro { display: flex; justify-content: flex-end; gap: 12px; align-items: end; border-bottom: 1px solid var(--line); padding-bottom: 15px; }
.text-link { font-size: 13px; color: var(--primary); white-space: nowrap; }
.stage { display: flex; flex-direction: column; align-items: center; gap: 8px; padding: 24px 0 8px; text-align: center; }
.mic { width: 112px; height: 112px; border-radius: 50%; border: 2px solid var(--primary-border); background: var(--primary-soft); color: var(--primary); display: grid; place-items: center; transition: transform .15s ease,background .15s ease; }
.mic .app-icon { font-size: 48px; }
.mic:hover:not(:disabled) { background: rgba(187,134,252,.2); }
.mic:disabled { opacity: .6; cursor: default; }
.mic.listening { background: var(--primary); color: #000; animation: pulse 1.4s ease-in-out infinite; }
.mic.speaking { border-color: var(--primary); }
@keyframes pulse {
  0%, 100% { box-shadow: 0 0 0 0 rgba(187,134,252,.45); }
  50% { box-shadow: 0 0 0 16px rgba(187,134,252,0); }
}
@media (prefers-reduced-motion: reduce) {
  .mic.listening { animation: none; }
}
.phase-text { margin: 6px 0 0; font-size: 16px; font-weight: 700; }
.slow-hint { margin: 2px 0 0; font-size: 13px; color: var(--text-medium); }
.voice-line { display: flex; align-items: center; gap: 6px; margin: 0; }
.voice-line .app-icon { font-size: 17px; }
.toggle { display: flex; gap: 8px; align-items: center; font-size: 13px; margin-top: 4px; cursor: pointer; }
.stage .error { margin: 4px 0 0; }
.typed-row { display: flex; gap: 8px; }
.typed-row input { flex: 1; min-width: 0; padding: 9px 10px; border: 1px solid var(--field); border-radius: 4px; }
.exchange { display: flex; flex-direction: column; gap: 10px; }
.bubble { padding: 10px 14px; border-radius: 4px; overflow-wrap: anywhere; }
.bubble p { margin: 0; }
.bubble .who { display: block; font-size: 11px; font-weight: 700; color: var(--text-medium); margin-bottom: 4px; }
.bubble.user { align-self: flex-end; max-width: 85%; background: var(--primary-soft); border-left: 3px solid var(--primary); }
.bubble.agent { border: 1px solid var(--line); border-left: 2px solid var(--line); }
.panel { padding: 14px 16px; display: flex; flex-direction: column; gap: 10px; }
.panel .section-title { margin: 0 0 2px; font-size: 15px; }
.voice { display: flex; flex-direction: column; gap: 10px; padding: 10px 12px; border: 1px solid var(--line); border-radius: 4px; }
.voice.active { border-color: var(--primary-border); background: var(--primary-soft); }
.voice-head { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
.voice-name { font-weight: 600; font-size: 14px; }
.voice-head .muted { font-size: 12px; }
.row { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
.field { display: flex; flex-direction: column; gap: 5px; font-size: 12px; color: var(--text-medium); }
.field input { padding: 9px 10px; border: 1px solid var(--field); border-radius: 4px; font-size: 14px; }
.field select { padding: 9px 10px; border: 1px solid var(--field); border-radius: 4px; font-size: 14px; max-width: 220px; }
.more { border-top: 1px solid var(--line); padding-top: 10px; }
.more>summary { display: flex; align-items: center; gap: 6px; cursor: pointer; font-size: 13px; font-weight: 600; color: var(--primary); list-style: none; }
.more>summary::-webkit-details-marker { display: none; }
.more[open]>summary { margin-bottom: 10px; }
.details-body { display: flex; flex-direction: column; gap: 8px; }
.details-body .muted { margin: 0; }
.note { margin: 0; font-size: 12px; }
@media (max-width: 640px) {
  .stage { padding: 16px 0 4px; }
  .mic { width: 96px; height: 96px; }
}
</style>
