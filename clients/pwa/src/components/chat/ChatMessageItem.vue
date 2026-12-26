<script setup lang="ts">
import { computed, ref } from "vue";
import type { ChatMessage } from "@/api";
import { selectedAgent } from "@/api/agents";
import AgentAvatar from "@/components/AgentAvatar.vue";
import AppIcon from "@/components/AppIcon.vue";
import ChatRichContent from "@/components/ChatRichContent.vue";
import ChatQuote from "@/components/chat/ChatQuote.vue";
import MarkdownContent from "@/components/MarkdownContent.vue";
import ReferenceCard from "@/components/ReferenceCard.vue";
import { time } from "@/utils/format";
import {
	canStartSwipe,
	SWIPE_REPLY_PX,
	type SwipeStart,
	swipeIntent,
	swipeOffset,
} from "@/utils/swipeReply";

/**
 * チャットの発言 1 件（チャット画面と過去の会話で共通）。`replyable` なら、左へのスワイプ（タッチ）か
 * 返信ボタン（マウス・キーボード）で `reply` を出す。引用を押すと `jump`（返信先の id）を出す。
 */
const props = defineProps<{ message: ChatMessage; replyable?: boolean }>();
const emit = defineEmits<{ reply: []; jump: [id: string] }>();

const offset = ref(0);
const swiping = ref(false);
const armed = computed(() => offset.value >= SWIPE_REPLY_PX);
let start: (SwipeStart & { pointerId: number }) | undefined;

function onPointerDown(event: PointerEvent) {
	// マウスのドラッグは文字の選択に使うので、指とペンだけ。
	if (!props.replyable || event.pointerType === "mouse" || !event.isPrimary)
		return;
	if (!canStartSwipe(event.clientX, window.innerWidth)) return;
	start = { x: event.clientX, y: event.clientY, pointerId: event.pointerId };
}
function onPointerMove(event: PointerEvent) {
	if (!start || event.pointerId !== start.pointerId) return;
	const now = { x: event.clientX, y: event.clientY };
	if (!swiping.value) {
		const intent = swipeIntent(start, now);
		if (intent !== "swipe") {
			if (intent === "ignore") start = undefined;
			return;
		}
		swiping.value = true;
		// 指が発言の外へ出ても続ける。
		(event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
	}
	const before = armed.value;
	offset.value = swipeOffset(start.x, now.x);
	if (armed.value && !before) navigator.vibrate?.(10);
}
function onPointerEnd(event: PointerEvent) {
	if (start && event.pointerId !== start.pointerId) return;
	const reply = event.type === "pointerup" && swiping.value && armed.value;
	start = undefined;
	swiping.value = false;
	offset.value = 0;
	if (reply) emit("reply");
}
</script>

<template>
  <article
    class="message"
    :class="[message.role, { replyable, swiping }]"
    :style="offset ? { transform: `translateX(${-offset}px)` } : undefined"
    @pointerdown="onPointerDown"
    @pointermove="onPointerMove"
    @pointerup="onPointerEnd"
    @pointercancel="onPointerEnd"
  >
    <AgentAvatar v-if="message.role === 'agent'" :src="selectedAgent?.avatarUrl" :size="30" />
    <div v-else class="avatar"><AppIcon name="person" /></div>
    <div class="message-body">
      <div class="message-meta">
        <strong>{{ message.role === 'agent' ? (selectedAgent?.name ?? 'エージェント') : 'あなた' }}</strong>
        <span v-if="message.notification" class="notice-badge">お知らせ</span>
        <time>{{ time(message.createdAt) }}</time>
      </div>
      <button v-if="message.replyTo" type="button" class="quote" aria-label="返信先のメッセージへ移動" @click="emit('jump', message.replyTo.id)"><ChatQuote :quote="message.replyTo" /></button>
      <MarkdownContent :source="message.content" />
      <ChatRichContent :embeds="message.embeds" :files="message.files" />
      <ReferenceCard v-for="(reference, index) in message.references" :key="`${message.id}-${index}`" :reference="reference" />
    </div>
    <button v-if="replyable" type="button" class="reply-button" aria-label="返信" title="返信" @click="emit('reply')"><AppIcon name="reply" /></button>
    <span v-if="offset" class="swipe-hint" :class="{ armed }" :style="{ opacity: Math.min(1, offset / SWIPE_REPLY_PX) }" aria-hidden="true"><AppIcon name="reply" /></span>
  </article>
</template>

<style scoped>
.message { position: relative; display: flex; gap: 10px; margin-bottom: 18px; max-width: 92%; transition: transform .18s ease-out; }
.message.user { margin-left: auto; flex-direction: row-reverse; align-items: center; }
/* 横の動きだけをこちらで受け取る（縦スクロールはブラウザのまま）。 */
.message.replyable { touch-action: pan-y; }
.message.swiping { transition: none; user-select: none; -webkit-user-select: none; }
.avatar { width: 30px; height: 30px; display: grid; place-items: center; flex: none; border-radius: 50%; color: var(--text-medium); background: var(--surface-2); border: 1px solid var(--line); }
.message-body { min-width: 0; flex: 1; }
.message-meta { display: flex; gap: 8px; align-items: center; margin-bottom: 5px; }
.message-meta strong { font-size: 12px; }
.message-meta time { font-size: 11px; color: var(--text-medium); }
.notice-badge { font-size: 11px; color: var(--primary); border: 1px solid var(--primary-border); border-radius: 6px; padding: 1px 6px; }
.quote { display: block; max-width: 100%; margin: 0 0 6px; padding: 0; border: 0; background: transparent; cursor: pointer; }
.user .message-meta { display: none; }
.user .message-body { flex: 0 1 auto; background: var(--primary-soft); border-radius: 20px; padding: 9px 16px; }
.agent .message-body { background: var(--surface-2); border-radius: 16px; padding: 10px 16px 12px; }
.message.highlight .message-body { animation: highlight 1.4s ease-out; }
@keyframes highlight { from { box-shadow: 0 0 0 2px var(--primary); } to { box-shadow: 0 0 0 2px transparent; } }
.reply-button { flex: none; align-self: center; width: 32px; height: 32px; display: grid; place-items: center; border: 0; border-radius: 50%; color: var(--text-medium); background: transparent; opacity: 0; }
.reply-button .material-symbols-outlined { font-size: 20px; }
.message:hover .reply-button, .reply-button:focus-visible { opacity: 1; }
.reply-button:hover { color: var(--text-high); background: rgba(255,255,255,.06); }
/* タッチの端末ではスワイプで返信するので、場所を取らない（読み上げソフトからは押せる）。 */
@media (hover: none) {
  .reply-button:not(:focus-visible) { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
}
.swipe-hint { position: absolute; top: 50%; left: 100%; width: 32px; height: 32px; margin: -16px 0 0 12px; display: grid; place-items: center; border-radius: 50%; color: var(--text-medium); background: var(--surface-2); }
.swipe-hint.armed { color: #000; background: var(--primary); }
.swipe-hint .material-symbols-outlined { font-size: 20px; }
@media (max-width: 640px) {
  .message { max-width: 100%; margin-bottom: 15px; }
}
@media (prefers-reduced-motion: reduce) {
  .message { transition: none; }
}
</style>
