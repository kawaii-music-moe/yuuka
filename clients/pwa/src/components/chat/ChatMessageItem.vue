<script setup lang="ts">
import type { ChatMessage } from "@/api";
import { selectedAgent } from "@/api/agents";
import AgentAvatar from "@/components/AgentAvatar.vue";
import AppIcon from "@/components/AppIcon.vue";
import ChatRichContent from "@/components/ChatRichContent.vue";
import MarkdownContent from "@/components/MarkdownContent.vue";
import ReferenceCard from "@/components/ReferenceCard.vue";
import { time } from "@/utils/format";

/** チャットの発言 1 件（チャット画面と過去の会話で共通）。 */
defineProps<{ message: ChatMessage }>();
</script>

<template>
  <article class="message" :class="message.role">
    <AgentAvatar v-if="message.role === 'agent'" :src="selectedAgent?.avatarUrl" :size="30" />
    <div v-else class="avatar"><AppIcon name="person" /></div>
    <div class="message-body">
      <div class="message-meta">
        <strong>{{ message.role === 'agent' ? (selectedAgent?.name ?? 'エージェント') : 'あなた' }}</strong>
        <span v-if="message.notification" class="notice-badge">お知らせ</span>
        <time>{{ time(message.createdAt) }}</time>
      </div>
      <MarkdownContent :source="message.content" />
      <ChatRichContent :embeds="message.embeds" :files="message.files" />
      <ReferenceCard v-for="reference in message.references" :key="`${message.id}-${reference.href}`" :reference="reference" />
    </div>
  </article>
</template>

<style scoped>
.message { display: flex; gap: 10px; margin-bottom: 18px; max-width: 92%; }
.message.user { margin-left: auto; flex-direction: row-reverse; align-items: center; }
.avatar { width: 30px; height: 30px; display: grid; place-items: center; flex: none; border-radius: 50%; color: var(--text-medium); background: var(--surface-2); border: 1px solid var(--line); }
.message-body { min-width: 0; flex: 1; }
.message-meta { display: flex; gap: 8px; align-items: center; margin-bottom: 5px; }
.message-meta strong { font-size: 12px; }
.message-meta time { font-size: 11px; color: var(--text-medium); }
.notice-badge { font-size: 11px; color: var(--primary); border: 1px solid var(--primary-border); border-radius: 6px; padding: 1px 6px; }
.user .message-meta { display: none; }
.user .message-body { flex: 0 1 auto; background: var(--primary-soft); border-radius: 20px; padding: 9px 16px; }
.agent .message-body { background: var(--surface-2); border-radius: 16px; padding: 10px 16px 12px; }
@media (max-width: 640px) {
  .message { max-width: 100%; margin-bottom: 15px; }
}
</style>
