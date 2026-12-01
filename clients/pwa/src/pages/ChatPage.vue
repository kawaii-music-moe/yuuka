<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import {
	ApiError,
	agentGateway,
	type ChatActivity,
	type ChatMessage,
} from "@/api";
import { selectedAgent } from "@/api/agents";
import AgentAvatar from "@/components/AgentAvatar.vue";
import AppIcon from "@/components/AppIcon.vue";
import ChatRichContent from "@/components/ChatRichContent.vue";
import ChatComposer from "@/components/chat/ChatComposer.vue";
import MarkdownContent from "@/components/MarkdownContent.vue";
import PageState from "@/components/PageState.vue";
import ReferenceCard from "@/components/ReferenceCard.vue";
import { useAsyncState } from "@/composables/useAsyncState";
import { prepareChatAttachment } from "@/utils/chatAttachments";
import {
	describeChatActivity,
	describeChatError,
	SLOW_REPLY_HINT_MS,
} from "@/utils/chatReply";
import { time } from "@/utils/format";

const messages = ref<ChatMessage[]>([]);
const composer = ref<InstanceType<typeof ChatComposer>>();
// 読み込みの失敗と送信の失敗は、同じ場所（スレッドの上）に出す。
const { loading, error, run } = useAsyncState();
const sending = ref(false);
const slow = ref(false);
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
			slow.value = false;
			activity.value = undefined;
			pending = undefined;
			await scrollToLatest();
		}
	}
}
async function load() {
	const history = await run(
		() => agentGateway.listChatMessages(),
		"チャット履歴を取得できません。",
	);
	if (!history) return;
	messages.value = history;
	// スレッドは読み込みが終わってから表示されるので、スクロールはその後にする。開いたときは一気に最新へ。
	await scrollToLatest("auto");
	// 直近が自分の発言のままなら、応答待ち（サーバーはバックグラウンドで生成中）の可能性がある。リロードしても待ちを再開する。
	const last = history.at(-1);
	if (last?.role === "user")
		awaitReply((options) =>
			agentGateway.waitForChatReply(last.id, options),
		).catch(() => undefined);
}
async function send({ content, files }: { content: string; files: File[] }) {
	if (sending.value) return;
	error.value = "";
	// 送信中の自分の発言は、添付をこの端末のファイルのまま（object URL で）表示しておく。
	const localFiles = files.map((file, index) => ({
		id: `local-${index}`,
		name: file.name,
		mimeType: file.type,
		url: URL.createObjectURL(file),
	}));
	const local: ChatMessage = {
		id: `local-${Date.now()}`,
		role: "user",
		content,
		createdAt: new Date().toISOString(),
		files: localFiles,
	};
	messages.value.push(local);
	await scrollToLatest();
	try {
		const attachments = await Promise.all(files.map(prepareChatAttachment));
		await awaitReply((options) =>
			agentGateway.sendChatMessage(content, attachments, options),
		);
	} catch (cause) {
		// 同期的に拒否された（サーバーに保存されていない）発言は取り消して入力欄へ戻し、そのまま再送できるようにする。
		if (
			!(cause instanceof ApiError) ||
			[400, 409, 413, 429].includes(cause.status ?? 0)
		) {
			messages.value = messages.value.filter((message) => message !== local);
			localFiles.forEach((file) => {
				URL.revokeObjectURL(file.url);
			});
			composer.value?.restore(content, files);
			if (!(cause instanceof ApiError))
				error.value = "添付ファイルを読み込めませんでした。";
			else if (cause.status === 413)
				error.value = "添付ファイルが大きすぎます。";
		}
	}
}
onMounted(load);
onBeforeUnmount(() => pending?.abort());
</script>
<template>
  <section class="chat-page">
    <div class="chat-intro"><RouterLink to="/notes" class="text-link">共有ノート</RouterLink></div>
    <PageState :loading="loading" :error="error"/>
    <div v-if="!loading" ref="thread" class="thread">
      <article v-for="message in messages" :key="message.id" class="message" :class="message.role">
        <AgentAvatar v-if="message.role === 'agent'" :src="selectedAgent?.avatarUrl" :size="30" />
        <div v-else class="avatar"><AppIcon name="person" /></div>
        <div class="message-body">
          <div class="message-meta">
            <strong>{{ message.role === 'agent' ? (selectedAgent?.name ?? 'エージェント') : 'あなた' }}</strong>
            <time>{{ time(message.createdAt) }}</time>
          </div>
          <MarkdownContent :source="message.content" />
          <ChatRichContent :embeds="message.embeds" :files="message.files" />
          <ReferenceCard v-for="reference in message.references" :key="`${message.id}-${reference.href}`" :reference="reference" />
        </div>
      </article>
      <div v-if="sending" class="typing" role="status"><span></span><span></span><span></span> {{ typingLabel }}<em v-if="slow">（時間がかかっています。しばらくお待ちください）</em></div>
    </div>
    <ChatComposer ref="composer" :disabled="sending" @send="send" />
  </section>
</template>
<style scoped>
.chat-page { max-width: 820px; margin: 0 auto; }
.chat-intro { display: flex; justify-content: flex-end; align-items: end; border-bottom: 1px solid var(--line); padding-bottom: 15px; }
.text-link { font-size: 13px; color: var(--primary); white-space: nowrap; }
.thread { min-height: calc(100dvh - 194px); max-height: calc(100dvh - 194px); overflow-y: auto; padding: 18px 2px; }
.message { display: flex; gap: 10px; margin-bottom: 18px; max-width: 92%; }
.message.user { margin-left: auto; flex-direction: row-reverse; align-items: center; }
.avatar { width: 30px; height: 30px; display: grid; place-items: center; flex: none; border-radius: 50%; color: var(--text-medium); background: var(--surface-2); border: 1px solid var(--line); }
.message-body { min-width: 0; flex: 1; }
.message-meta { display: flex; gap: 8px; align-items: center; margin-bottom: 5px; }
.message-meta strong { font-size: 12px; }
.message-meta time { font-size: 11px; color: var(--text-medium); }
.user .message-meta { display: none; }
.user .message-body { flex: 0 1 auto; background: var(--primary-soft); border-radius: 20px; padding: 9px 16px; }
.agent .message-body { background: var(--surface-2); border-left: 3px solid var(--line); border-radius: 16px; padding: 10px 16px 12px; }
.typing { font-size: 12px; color: var(--text-medium); display: flex; gap: 4px; align-items: center; }
.typing em { font-style: normal; margin-left: 4px; }
.typing span { width: 5px; height: 5px; background: var(--text-medium); border-radius: 50%; }
@media (max-width: 640px) {
  .chat-page { margin: 0 -16px; }
  .chat-intro { padding: 0 16px 12px; }
  .thread { padding: 16px; min-height: calc(100dvh - 128px); max-height: calc(100dvh - 128px); }
  .message { max-width: 100%; margin-bottom: 15px; }
  .chat-page>.composer { position: sticky; bottom: 8px; margin: 8px 12px 0; }
}
</style>
