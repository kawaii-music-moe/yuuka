<script setup lang="ts">
import {
	computed,
	nextTick,
	onBeforeUnmount,
	onMounted,
	ref,
	watch,
} from "vue";
import {
	ApiError,
	agentGateway,
	type ChatActivity,
	type ChatMessage,
	type ChatReplyTo,
} from "@/api";
import { selectedAgent, selectedAgentId } from "@/api/agents";
import ChatComposer from "@/components/chat/ChatComposer.vue";
import ChatMessageItem from "@/components/chat/ChatMessageItem.vue";
import PageState from "@/components/PageState.vue";
import { useAsyncState } from "@/composables/useAsyncState";
import { encodeChatAttachment, type PickedFile } from "@/utils/chatAttachments";
import { canReplyTo, quoteOf } from "@/utils/chatQuote";
import {
	describeChatActivity,
	describeChatError,
	SLOW_REPLY_HINT_MS,
} from "@/utils/chatReply";
import {
	advanceReadId,
	firstUnreadMessage,
	loadReadId,
	saveReadId,
} from "@/utils/chatUnread";
import { localDateKey } from "@/utils/format";
import { frameThrottle } from "@/utils/frameThrottle";

const messages = ref<ChatMessage[]>([]);
const composer = ref<InstanceType<typeof ChatComposer>>();
// 読み込みの失敗と送信の失敗は、同じ場所（スレッドの上）に出す。
const { loading, error, run } = useAsyncState();
const sending = ref(false);
const slow = ref(false);
// 停止ボタンを押してから、取り消しが届くまで。
const stopping = ref(false);
// 直前に送った本文と添付（取り消したら入力欄へ戻して、直して送り直せるようにする）。
let lastSent:
	| { content: string; files: PickedFile[]; replyTo?: ChatReplyTo }
	| undefined;
// 返信先（発言を左へスワイプするか、返信ボタンで選ぶ）。
const replyTo = ref<ChatReplyTo>();
function startReply(message: ChatMessage) {
	replyTo.value = quoteOf(message);
	composer.value?.focus();
}
// 応答待ちの進行状況（「〇〇が入力中...」「〇〇が△△を呼び出し中...」）。
const activity = ref<ChatActivity>();
const typingLabel = computed(() =>
	describeChatActivity(selectedAgent.value?.name, activity.value),
);
const thread = ref<HTMLElement>();
// 応答待ち（ポーリング）を、画面を離れたときに止めるための AbortController。
let pending: AbortController | undefined;
async function scrollToLatest(behavior: ScrollBehavior = "smooth") {
	await nextTick();
	thread.value?.scrollTo({ top: thread.value.scrollHeight, behavior });
}
// どこまで読んだか（このエージェントで最後に表示しきった発言の id。この端末だけに覚える）。
// エージェントを切り替えるとこの画面は作り直される（AppShell の :key）。
const agentId = selectedAgentId.value;
let readId = loadReadId(agentId);
/** 開いたとき、未読（まだ読んでいないエージェントの発言）の先頭を画面の上端に合わせる。 */
async function scrollToMessage(id: string) {
	await nextTick();
	const el = thread.value;
	const target = el?.querySelector(`[data-message-id="${CSS.escape(id)}"]`);
	if (!el || !target) return;
	const padding = Number.parseFloat(getComputedStyle(el).paddingTop) || 0;
	const top =
		el.scrollTop +
		target.getBoundingClientRect().top -
		el.getBoundingClientRect().top -
		padding;
	el.scrollTo({ top, behavior: "auto" });
}
/** 引用を押したら、返信先の発言を見せて少しの間目立たせる（前の日の発言は今日のチャット欄に無いので何もしない）。 */
function jumpToMessage(id: string) {
	const target = thread.value?.querySelector<HTMLElement>(
		`[data-message-id="${CSS.escape(id)}"]`,
	);
	if (!target) return;
	target.scrollIntoView({ block: "center", behavior: "smooth" });
	target.classList.add("highlight");
	setTimeout(() => target.classList.remove("highlight"), 1500);
}
/** 下端まで画面に出た発言を読んだことにする（画面を見ている間だけ）。 */
function markRead() {
	const el = thread.value;
	if (!el || document.visibilityState !== "visible") return;
	const bottom = el.getBoundingClientRect().bottom + 1;
	const seen = [...el.querySelectorAll<HTMLElement>("[data-message-id]")]
		.filter((item) => item.getBoundingClientRect().bottom <= bottom)
		.map((item) => item.dataset.messageId ?? "");
	const next = advanceReadId(readId, seen);
	if (next === undefined || next === readId) return;
	readId = next;
	saveReadId(agentId, next);
}
// スクロールは 1 フレームに何度も届くので、全発言のレイアウトを読む markRead は 1 フレーム 1 回に間引く（#331）。
const markReadOnScroll = frameThrottle(markRead);
// 見ている間に届いた発言（応答・お知らせ）も、画面に出たら読んだことにする。
watch(
	() => messages.value.length,
	() => nextTick(markRead),
);
const describeError = (cause: unknown) =>
	describeChatError(cause, {
		timeout:
			"エージェントの応答を待ちきれませんでした。しばらくしてから、画面を開き直して履歴を確認してください。",
	});
/** 応答待ちの共通処理（送信直後・リロード後の再開の両方）。待機中は入力を無効化しタイピング表示を出す。 */
async function awaitReply(
	wait: (options: {
		signal: AbortSignal;
		onTick: (info: { elapsedMs: number }) => void;
		onActivity: (activity: ChatActivity) => void;
	}) => Promise<ChatMessage>,
) {
	pending?.abort();
	const controller = new AbortController();
	pending = controller;
	sending.value = true;
	slow.value = false;
	activity.value = undefined;
	try {
		const reply = await wait({
			signal: controller.signal,
			onTick: ({ elapsedMs }) => {
				slow.value = elapsedMs >= SLOW_REPLY_HINT_MS;
			},
			onActivity: (next) => {
				if (pending === controller) activity.value = next;
			},
		});
		messages.value.push(reply);
	} catch (cause) {
		if (controller.signal.aborted) return;
		error.value = describeError(cause);
		throw cause;
	} finally {
		if (pending === controller) {
			sending.value = false;
			stopping.value = false;
			lastSent = undefined;
			slow.value = false;
			activity.value = undefined;
			pending = undefined;
			await scrollToLatest();
		}
	}
	// 応答を待つ間に 0 時を過ぎていたら、ここで今日の分へ切り替える。
	refreshIfNewDay();
}
// チャット欄は今日（ローカル暦日）の発言だけを出し、毎日 0 時に空にする（過去の日は「過去の会話」で読む）。
let day = localDateKey(new Date());
let midnightTimer: ReturnType<typeof setTimeout> | undefined;
function scheduleMidnight() {
	clearTimeout(midnightTimer);
	const now = new Date();
	const next = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
	midnightTimer = setTimeout(
		() => {
			refreshIfNewDay();
			scheduleMidnight();
		},
		next.getTime() - now.getTime() + 1000,
	);
}
/** 日付が変わっていたら今日の分を読み直す。応答待ちの間は、待ち終えてから切り替える。 */
function refreshIfNewDay() {
	if (localDateKey(new Date()) === day || sending.value || loading.value)
		return;
	load();
}
function onVisibility() {
	if (document.visibilityState !== "visible") return;
	refreshIfNewDay();
	markRead();
}
async function load() {
	day = localDateKey(new Date());
	const history = await run(
		() => agentGateway.listChatMessages(day),
		"チャット履歴を取得できません。",
	);
	if (!history) return;
	messages.value = history;
	// 置き換えで消えた送信中の発言の添付プレビューを解放する（サーバーの履歴は object URL を持たない）。
	revokeLocalUrls();
	// スレッドは読み込みが終わってから表示されるので、スクロールはその後にする。開いたときは一気に、
	// 未読があればその先頭（画面の上端）へ、無ければ最新へ。
	const unread = firstUnreadMessage(history, readId);
	if (unread) await scrollToMessage(unread.id);
	else await scrollToLatest("auto");
	markRead();
	// 直近が自分の発言のままなら、応答待ち（サーバーはバックグラウンドで生成中）の可能性がある。リロードしても待ちを再開する
	// （後から届いたお知らせは返信ではないので飛ばして見る）。
	const last = [...history].reverse().find((m) => !m.notification);
	if (last?.role === "user")
		awaitReply((options) =>
			agentGateway.waitForChatReply(last.id, options),
		).catch(() => undefined);
}
// 送信中の自分の発言に表示している添付の object URL。発言を表示している間は残し、履歴の読み直しで
// messages を置き換えるとき・画面を離れるときに解放する（解放しないと元の File がページを閉じるまで残る・#331）。
const localUrls = new Set<string>();
function revokeLocalUrls(urls: Iterable<string> = localUrls) {
	for (const url of [...urls]) {
		URL.revokeObjectURL(url);
		localUrls.delete(url);
	}
}
async function send(payload: { content: string; files: PickedFile[] }) {
	if (sending.value) return;
	error.value = "";
	const { content, files } = payload;
	const quote = replyTo.value;
	replyTo.value = undefined;
	lastSent = { content, files, replyTo: quote };
	// 送信中の自分の発言は、添付をこの端末のファイルのまま（object URL で）表示しておく。
	const localFiles = files.map(({ original }, index) => {
		const url = URL.createObjectURL(original);
		localUrls.add(url);
		return {
			id: `local-${index}`,
			name: original.name,
			mimeType: original.type,
			url,
		};
	});
	const local: ChatMessage = {
		id: `local-${Date.now()}`,
		role: "user",
		content,
		createdAt: new Date().toISOString(),
		files: localFiles,
		replyTo: quote,
	};
	messages.value.push(local);
	await scrollToLatest();
	try {
		const attachments = await Promise.all(files.map(encodeChatAttachment));
		await awaitReply((options) =>
			agentGateway.sendChatMessage(content, attachments, {
				...options,
				replyToId: quote?.id,
				// 仮の id を保存された id に置き換え、自分の発言にもすぐ返信できるようにする。
				onAccepted: (messageId) => {
					const sent = messages.value.find(({ id }) => id === local.id);
					if (sent) sent.id = messageId;
				},
			}),
		);
	} catch (cause) {
		// 同期的に拒否された（サーバーに保存されていない）発言は取り消して入力欄へ戻し、そのまま再送できるようにする。
		if (
			!(cause instanceof ApiError) ||
			[400, 409, 413, 429].includes(cause.status ?? 0)
		) {
			messages.value = messages.value.filter(({ id }) => id !== local.id);
			revokeLocalUrls(localFiles.map((file) => file.url));
			composer.value?.restore(content, files);
			replyTo.value = quote;
			if (!(cause instanceof ApiError))
				error.value = "添付ファイルを読み込めませんでした。";
			else if (cause.status === 413)
				error.value = "添付ファイルが大きすぎます。";
		}
	}
}
/**
 * 応答待ちのターンを取り消す（間違えて送ったとき）。サーバーは取り消した旨の通知を返すので、応答待ちはそれを受け取って終わる。
 * 送った直後（サーバーが受け付ける前）は取り消す対象がまだ無いので、少し待って何度か試す。
 */
async function stop() {
	if (!sending.value || stopping.value) return;
	stopping.value = true;
	error.value = "";
	const sent = lastSent;
	try {
		for (let attempt = 0; attempt < 5 && sending.value; attempt++) {
			if (await agentGateway.cancelChatTurn()) {
				// 送った内容を入力欄へ戻す（リロード後に再開した応答待ちは、戻すものが無い）。
				if (sent) {
					composer.value?.restore(sent.content, sent.files);
					replyTo.value = sent.replyTo;
				}
				lastSent = undefined;
				return;
			}
			await new Promise((resolve) => setTimeout(resolve, 700));
		}
		if (sending.value) error.value = "送信を取り消せませんでした。";
		stopping.value = false;
	} catch {
		error.value = "送信を取り消せませんでした。";
		stopping.value = false;
	}
}
onMounted(() => {
	load();
	scheduleMidnight();
	document.addEventListener("visibilitychange", onVisibility);
});
onBeforeUnmount(() => {
	pending?.abort();
	clearTimeout(midnightTimer);
	markReadOnScroll.cancel();
	document.removeEventListener("visibilitychange", onVisibility);
	revokeLocalUrls();
});
</script>
<template>
  <section class="chat-page">
    <div class="chat-intro"><RouterLink to="/notes?from=chat" class="text-link">共有ノート</RouterLink></div>
    <PageState :loading="loading" :error="error"/>
    <div v-if="!loading" ref="thread" class="thread" @scroll.passive="markReadOnScroll">
      <ChatMessageItem v-for="message in messages" :key="message.id" :message="message" :data-message-id="message.id" :replyable="canReplyTo(message)" @reply="startReply(message)" @jump="jumpToMessage" />
      <div v-if="sending" class="typing" role="status"><span></span><span></span><span></span> {{ typingLabel }}<em v-if="slow">（時間がかかっています。しばらくお待ちください）</em></div>
    </div>
    <ChatComposer ref="composer" :disabled="sending" :latest-reply="messages.at(-1)" :busy="sending" :stopping="stopping" :reply-to="replyTo" @send="send" @stop="stop" @cancel-reply="replyTo = undefined" />
  </section>
</template>
<style scoped>
.chat-page { max-width: 820px; margin: 0 auto; }
.chat-intro { display: flex; justify-content: flex-end; align-items: end; border-bottom: 1px solid var(--line); padding-bottom: 15px; }
.text-link { font-size: 13px; color: var(--primary); white-space: nowrap; }
.thread { min-height: calc(100dvh - 194px); max-height: calc(100dvh - 194px); overflow-x: hidden; overflow-y: auto; padding: 18px 2px; }
.typing { font-size: 12px; color: var(--text-medium); display: flex; flex-wrap: wrap; gap: 4px; align-items: center; }
/* 「時間がかかっています」は入力中表示の下の行に出す（同じ行に詰めると細かく折り返される）。 */
.typing em { font-style: normal; flex-basis: 100%; }
.typing span { width: 5px; height: 5px; background: var(--text-medium); border-radius: 50%; }
@media (max-width: 640px) {
  .chat-page { margin: 0 -16px; }
  .chat-intro { padding: 0 16px 12px; }
  .thread { padding: 16px; min-height: calc(100dvh - 128px); max-height: calc(100dvh - 128px); }
  .chat-page>.composer { position: sticky; bottom: 8px; margin: 8px 12px 0; }
}
</style>
