<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import type { ChatReplyTo } from "@/api";
import type { IconName } from "@/icons";
import {
	CHAT_ATTACHMENT_ACCEPT,
	chatAttachmentError,
	chatAttachmentSizeError,
	type MediaKind,
	mediaKind,
	type PickedFile,
	pickFile,
} from "@/utils/chatAttachments";
import { isTouchPrimary } from "@/utils/touch";
import { ChatReplySpeaker } from "@/voice/chatSpeaker";
import {
	type HandsFreeEvent,
	type HandsFreePhase,
	handsFreeActive,
	LONG_PRESS_MS,
	nextHandsFree,
} from "@/voice/handsFree";
import { listenOnce, speechInputAvailable } from "@/voice/speechInput";
import AppIcon from "../AppIcon.vue";
import ChatQuote from "./ChatQuote.vue";

// Discord 風の入力バー（＋で添付、カメラで撮って添付・本文・送信）。本文か添付のどちらかがあれば送信できる。
// 送信が同期的に拒否されたときは、親が `restore` で本文と添付を戻す。
// 本文も添付も無いときは送信の代わりにマイクを出す。話すと文字起こしして、そのままチャットとして送る。
// マイクを長押しするとハンズフリーモード（聞き取り → 送信 → 返事を読み上げる → また聞き取り、を止めるまで繰り返す）。
// 返事は `latestReply`（スレッドの最後の発言）から受け取る。
// 応答待ち（`busy`）の間は右端を停止ボタンにする（間違えて送ったときに止める・押すと `stop`）。
const props = defineProps<{
	disabled: boolean;
	busy?: boolean;
	stopping?: boolean;
	latestReply?: { id: string; role: "user" | "agent"; content: string };
	/** 返信先（入力欄の上に出す・× で `cancelReply`）。 */
	replyTo?: ChatReplyTo;
}>();
const emit = defineEmits<{
	send: [payload: { content: string; files: PickedFile[] }];
	stop: [];
	cancelReply: [];
}>();

type Pending = { id: number; file: PickedFile; previewUrl?: string };
let nextId = 0;
/** サムネイルを出せない添付に付けるアイコン。 */
const KIND_ICONS: Record<MediaKind, IconName> = {
	image: "image",
	audio: "music_note",
	video: "movie",
	file: "description",
};

const draft = ref("");
const pending = ref<Pending[]>([]);
const error = ref("");
const input = ref<HTMLTextAreaElement>();
const picker = ref<HTMLInputElement>();
/** スマホ・タブレットか。写真を撮るボタンを出し、Enter は改行にする。 */
const touchPrimary = isTouchPrimary();
/** 写真を撮って添付する（撮った写真は選んだファイルと同じように扱う）。 */
const camera = ref<HTMLInputElement>();
const canCapture = touchPrimary;
const canSend = computed(
	() => draft.value.trim() !== "" || pending.value.length > 0,
);

// 音声入力（Web Speech API）。聞き取り中は話している途中の文字を入力欄に出し、終わったらそのまま送る。
const canListen = speechInputAvailable();
const listening = ref(false);
let listenAbort: AbortController | undefined;
let unmounted = false;
/** 1 回の発話を聞き取る。話している途中の文字は入力欄に出す（`listenAbort` で止めると、そこまでの文字で終わる）。 */
function listen(): Promise<string> {
	listening.value = true;
	listenAbort = new AbortController();
	return listenOnce({
		signal: listenAbort.signal,
		onInterim: (interim) => {
			draft.value = interim;
		},
	});
}
const listenError = (cause: unknown) =>
	cause instanceof Error ? cause.message : "音声を聞き取れませんでした。";
async function toggleListening() {
	// 聞き取り中にもう一度押したら、そこまでの文字で送る。
	if (listening.value) {
		listenAbort?.abort();
		return;
	}
	if (props.disabled) return;
	error.value = "";
	try {
		const text = await listen();
		if (unmounted) return;
		listening.value = false;
		draft.value = text;
		if (text && !props.disabled) submit();
	} catch (cause) {
		if (unmounted) return;
		draft.value = "";
		error.value = listenError(cause);
	} finally {
		listening.value = false;
		listenAbort = undefined;
	}
}

// ハンズフリーモード（状態遷移は voice/handsFree.ts）。
const handsFree = ref<HandsFreePhase>("idle");
const handsFreeOn = computed(() => handsFreeActive(handsFree.value));
const handsFreeLabel = computed(
	() =>
		({
			listening: "聞いています",
			sending: "返事を待っています",
			speaking: "読み上げています",
			idle: "",
			stopped: "",
		})[handsFree.value],
);
let replySpeaker: ChatReplySpeaker | undefined;
/** 返事の待ちを打ち切る（止めたとき）。 */
let cancelWait: (() => void) | undefined;
const dispatch = (event: HandsFreeEvent) => {
	handsFree.value = nextHandsFree(handsFree.value, event);
};
// dispatch・await のあとの今の状態（handsFree.value を直接比べると TypeScript が前の比較で絞り込んだままになる）。
const phaseNow = (): HandsFreePhase => handsFree.value;

/** 送った発言への返事を待つ（`busy` が立って下りるまで）。返事が届かなかった（失敗・取り消し）ら undefined。 */
function waitForReply(before: string | undefined) {
	return new Promise<{ content: string } | undefined>((resolve) => {
		let started = props.busy;
		const finish = (reply?: { content: string }) => {
			stopWatch();
			cancelWait = undefined;
			resolve(reply);
		};
		const stopWatch = watch(
			() => [props.busy, props.latestReply] as const,
			([busy, reply]) => {
				if (busy) started = true;
				else if (started)
					finish(
						reply && reply.id !== before && reply.role === "agent"
							? reply
							: undefined,
					);
			},
		);
		cancelWait = () => finish(undefined);
	});
}

/** ハンズフリーモードを始める（長押しを離したとき。音を鳴らせるよう、ユーザー操作の中で呼ぶ）。 */
async function startHandsFree() {
	if (props.disabled || handsFreeOn.value || listening.value || !canListen)
		return;
	error.value = "";
	replySpeaker ??= new ChatReplySpeaker();
	const speaker = replySpeaker;
	dispatch({ type: "start" });
	await speaker.unlock();
	try {
		while (handsFree.value === "listening") {
			const text = await listen();
			listening.value = false;
			listenAbort = undefined;
			if (unmounted || phaseNow() !== "listening") {
				draft.value = "";
				return;
			}
			// 無音のまま終わったら止める。
			dispatch({ type: "heard", text });
			if (phaseNow() !== "sending" || props.disabled) {
				draft.value = "";
				dispatch({ type: "stop" });
				return;
			}
			const replied = waitForReply(props.latestReply?.id);
			draft.value = text;
			submit();
			const reply = await replied;
			if (unmounted || phaseNow() !== "sending") return;
			if (!reply) {
				// 送信や応答待ちに失敗した・取り消した（案内はスレッドの上に出る）。
				dispatch({ type: "error" });
				return;
			}
			dispatch({ type: "replied", speak: true });
			await speaker.speak(reply.content);
			if (unmounted || phaseNow() !== "speaking") return;
			dispatch({ type: "spoken" });
		}
	} catch (cause) {
		if (unmounted) return;
		draft.value = "";
		error.value = listenError(cause);
		dispatch({ type: "error" });
	} finally {
		listening.value = false;
		listenAbort = undefined;
	}
}

/** ハンズフリーモードを止める（止めるボタン・画面を離れたとき）。聞き取り途中の文字は送らない。 */
function stopHandsFree(event: HandsFreeEvent = { type: "stop" }) {
	if (!handsFreeOn.value) return;
	dispatch(event);
	listenAbort?.abort();
	cancelWait?.();
	replySpeaker?.stop();
}

// マイクの長押し。押して LONG_PRESS_MS 経ったら長押しとし、離したときにハンズフリーを始める
// （タッチでは離したときでないと音を鳴らせないため）。離した後の click では短押しの動作をしない。
const longPressed = ref(false);
let pressTimer: ReturnType<typeof setTimeout> | undefined;
let suppressClick = false;
function pressStart(event: PointerEvent) {
	suppressClick = false;
	if (event.button !== 0 || listening.value || handsFreeOn.value) return;
	if (props.disabled) return;
	clearTimeout(pressTimer);
	pressTimer = setTimeout(() => {
		pressTimer = undefined;
		longPressed.value = true;
		navigator.vibrate?.(30);
	}, LONG_PRESS_MS);
}
function pressEnd() {
	clearTimeout(pressTimer);
	pressTimer = undefined;
	if (!longPressed.value) return;
	longPressed.value = false;
	suppressClick = true;
	void startHandsFree();
}
function pressCancel() {
	clearTimeout(pressTimer);
	pressTimer = undefined;
	longPressed.value = false;
}
function onMicClick() {
	if (suppressClick) {
		suppressClick = false;
		return;
	}
	// ハンズフリーで読み上げている間に押したら、読み上げを止めて次を聞く。
	if (handsFree.value === "speaking") {
		replySpeaker?.stop();
		return;
	}
	toggleListening();
}
function onVisibility() {
	if (document.visibilityState === "hidden") stopHandsFree({ type: "leave" });
}
document.addEventListener("visibilitychange", onVisibility);

// 入力欄は 1 行から始め、内容に合わせて最大 8 行程度まで伸ばす（それ以上は欄の中でスクロール）。
const MAX_INPUT_HEIGHT = 200;
watch(draft, async () => {
	await nextTick();
	const el = input.value;
	if (!el) return;
	el.style.height = "auto";
	el.style.height = `${Math.min(el.scrollHeight, MAX_INPUT_HEIGHT)}px`;
});

function toPending(file: PickedFile): Pending {
	const { original } = file;
	return {
		id: nextId++,
		file,
		previewUrl:
			mediaKind(original.type) === "image"
				? URL.createObjectURL(original)
				: undefined,
	};
}
function release(item: Pending) {
	if (item.previewUrl) URL.revokeObjectURL(item.previewUrl);
}

async function addFiles(files: File[]) {
	const message = chatAttachmentError(pending.value.length, files);
	if (message) {
		error.value = message;
		return;
	}
	error.value = "";
	const added = pending.value.length;
	pending.value.push(...files.map((file) => toPending(pickFile(file))));
	// 大きさは縮小が終わるまで決まらない。超えていたら、今回選んだ分を外す。
	const items: Pending[] = [...pending.value];
	const prepared = await Promise.all(items.map((item) => item.file.prepared));
	const sizeError = chatAttachmentSizeError(
		// 待っている間に外したものと送ったものは数えない。
		prepared.filter((_, index) => pending.value.includes(items[index])),
	);
	if (!sizeError) return;
	items.slice(added).forEach(remove);
	error.value = sizeError;
}
function handlePick(event: Event) {
	const target = event.target as HTMLInputElement;
	addFiles([...(target.files ?? [])]);
	target.value = ""; // 同じファイルを選び直しても change が発火するようにする
}
// 画像などを入力欄へ貼り付けたときも添付にする。
function handlePaste(event: ClipboardEvent) {
	const files = [...(event.clipboardData?.files ?? [])];
	if (!files.length) return;
	event.preventDefault();
	addFiles(files);
}
function remove(item: Pending) {
	release(item);
	pending.value = pending.value.filter((other) => other !== item);
	error.value = "";
}

function submit() {
	// 聞き取り中は、聞き終えてから送る（Enter で途中の文字を送らない）。
	if (!canSend.value || listening.value) return;
	const payload = {
		content: draft.value.trim(),
		files: pending.value.map((item) => item.file),
	};
	pending.value.forEach(release);
	draft.value = "";
	pending.value = [];
	error.value = "";
	emit("send", payload);
}
function handleKeydown(event: KeyboardEvent) {
	if (event.key === "Escape" && props.replyTo && !event.isComposing) {
		emit("cancelReply");
		return;
	}
	// パソコン: Enter で送信、Shift + Enter で改行。スマホ・タブレットの画面上のキーボードでは Enter で改行し、
	// 送信はボタンで行う（Android と同じ。改行を入れたくても送信されてしまうため）。
	if (
		event.key === "Enter" &&
		!event.shiftKey &&
		!event.isComposing &&
		!touchPrimary
	) {
		event.preventDefault();
		submit();
	}
}

defineExpose({
	/** 返信先を選んだら、そのまま書き始められるようにする。 */
	focus() {
		input.value?.focus();
	},
	restore(content: string, files: PickedFile[]) {
		draft.value = content;
		pending.value = files.map(toPending);
	},
});
onBeforeUnmount(() => {
	stopHandsFree({ type: "leave" });
	// ハンズフリーで作った AudioContext を閉じる（作り直すたびに増えないように・#331）。
	replySpeaker?.close();
	replySpeaker = undefined;
	unmounted = true;
	clearTimeout(pressTimer);
	document.removeEventListener("visibilitychange", onVisibility);
	listenAbort?.abort();
	pending.value.forEach(release);
});
</script>

<template>
  <form class="composer" @submit.prevent="submit">
    <div v-if="replyTo" class="replying">
      <ChatQuote :quote="replyTo" />
      <button type="button" class="cancel-reply" aria-label="返信をやめる" title="返信をやめる" @click="emit('cancelReply')"><AppIcon name="close" /></button>
    </div>
    <ul v-if="pending.length" class="pending">
      <li v-for="item in pending" :key="item.id" :title="item.file.original.name">
        <img v-if="item.previewUrl" :src="item.previewUrl" :alt="item.file.original.name" />
        <span v-else class="file"><AppIcon :name="KIND_ICONS[mediaKind(item.file.original.type)]" /><small>{{ item.file.original.name }}</small></span>
        <button type="button" class="remove" :aria-label="`${item.file.original.name} を外す`" @click="remove(item)"><AppIcon name="close" /></button>
      </li>
    </ul>
    <p v-if="error" class="composer-error" role="alert">{{ error }}</p>
    <div v-if="handsFreeOn" class="hands-free" role="status">
      <AppIcon name="graphic_eq" />
      <span>ハンズフリー中・{{ handsFreeLabel }}</span>
      <button type="button" class="hands-free-stop" @click="stopHandsFree()">止める</button>
    </div>
    <div class="bar">
      <button type="button" class="icon-button attach" :disabled="disabled" aria-label="ファイルを添付" title="ファイルを添付" @click="picker?.click()"><AppIcon name="add_circle" /></button>
      <input ref="picker" class="file-input" type="file" multiple :accept="CHAT_ATTACHMENT_ACCEPT" @change="handlePick" />
      <template v-if="canCapture">
        <button type="button" class="icon-button attach" :disabled="disabled" aria-label="写真を撮って添付" title="写真を撮って添付" @click="camera?.click()"><AppIcon name="photo_camera" /></button>
        <input ref="camera" class="file-input" type="file" accept="image/*" capture="environment" @change="handlePick" />
      </template>
      <textarea ref="input" v-model="draft" rows="1" :disabled="disabled" :readonly="listening" :placeholder="listening ? '聞いています…' : 'メッセージを入力'" aria-label="メッセージ" @keydown="handleKeydown" @paste="handlePaste" />
      <button v-if="busy && !listening" type="button" class="icon-button stop" :disabled="stopping" aria-label="送信を取り消す" title="送信を取り消す" @click="emit('stop')"><AppIcon name="stop" /></button>
      <button v-else-if="listening || (canListen && !canSend)" type="button" class="icon-button mic" :class="{ listening: listening || longPressed }" :disabled="disabled && !listening" :aria-pressed="listening" :aria-label="listening ? '話し終えて送信' : '音声で入力（長押しでハンズフリー）'" :title="listening ? '話し終えて送信' : '音声で入力（長押しでハンズフリー）'" @click="onMicClick" @pointerdown="pressStart" @pointerup="pressEnd" @pointerleave="pressCancel" @pointercancel="pressCancel" @contextmenu.prevent><AppIcon :name="listening ? 'stop' : 'mic'" /></button>
      <button v-else-if="canSend" class="icon-button send" type="submit" :disabled="disabled" aria-label="送信" title="送信"><AppIcon name="send" /></button>
    </div>
  </form>
</template>

<style scoped>
/* Discord 風の角丸の入力バー。添付はバーの上にサムネイルで並べる。 */
.composer { margin-top: 8px; border-radius: 26px; background: #2a2a2a; border: 1px solid var(--line); }
.bar { display: flex; align-items: flex-end; gap: 2px; padding: 4px 8px; }
.bar textarea { flex: 1; min-width: 0; max-height: 200px; padding: 11px 6px; border: 0; resize: none; outline: 0; background: transparent; color: var(--text-high); line-height: 1.5; overflow-y: auto; }
.bar textarea::placeholder { color: var(--text-medium); }
.icon-button { flex: none; width: 40px; height: 40px; margin-bottom: 2px; display: grid; place-items: center; border: 0; border-radius: 50%; background: transparent; }
.icon-button:hover:not(:disabled) { background: rgba(255,255,255,.06); }
.icon-button:disabled { opacity: .5; cursor: default; }
.attach { color: var(--text-medium); }
.attach:hover:not(:disabled) { color: var(--text-high); }
.send { color: var(--primary); }
.stop { color: #000; background: var(--text-high); }
.stop:hover:not(:disabled) { background: #fff; }
.mic { color: var(--text-medium); touch-action: none; user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; }
.hands-free { display: flex; align-items: center; gap: 8px; margin: 8px 8px 0; padding: 6px 6px 6px 12px; border-radius: 999px; background: rgba(255,255,255,.06); color: var(--primary); font-size: 13px; }
.hands-free span { flex: 1; min-width: 0; }
.hands-free .material-symbols-outlined { font-size: 18px; }
.hands-free-stop { flex: none; padding: 4px 12px; border: 0; border-radius: 999px; background: var(--text-high); color: #000; font-size: 12px; }
.mic:hover:not(:disabled) { color: var(--text-high); }
.mic.listening, .mic.listening:hover { color: #000; background: var(--primary); animation: pulse 1.4s ease-in-out infinite; }
@keyframes pulse {
  0%, 100% { box-shadow: 0 0 0 0 rgba(187,134,252,.45); }
  50% { box-shadow: 0 0 0 8px rgba(187,134,252,0); }
}
@media (prefers-reduced-motion: reduce) {
  .mic.listening { animation: none; }
}
.file-input { display: none; }
.replying { display: flex; align-items: center; gap: 8px; padding: 12px 10px 2px 16px; }
.replying .chat-quote { flex: 1; }
.cancel-reply { flex: none; width: 32px; height: 32px; display: grid; place-items: center; border: 0; border-radius: 50%; background: transparent; color: var(--text-medium); }
.cancel-reply:hover { color: var(--text-high); background: rgba(255,255,255,.06); }
.cancel-reply .material-symbols-outlined { font-size: 18px; }
.pending { display: flex; gap: 8px; overflow-x: auto; margin: 0; padding: 12px 16px 4px; list-style: none; }
.pending li { position: relative; flex: none; width: 88px; height: 88px; border-radius: 12px; overflow: hidden; background: #1d1d1d; border: 1px solid var(--line); }
.pending img { width: 100%; height: 100%; object-fit: cover; }
.pending .file { height: 100%; display: grid; place-items: center; align-content: center; gap: 4px; padding: 6px; color: var(--text-medium); }
.pending .file small { max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 10px; }
.remove { position: absolute; top: 3px; right: 3px; width: 22px; height: 22px; display: grid; place-items: center; border: 0; border-radius: 50%; background: rgba(0,0,0,.7); color: #fff; }
.remove .material-symbols-outlined { font-size: 16px; }
.composer-error { margin: 0; padding: 8px 12px 0; font-size: 12px; color: #cf6679; }
</style>
