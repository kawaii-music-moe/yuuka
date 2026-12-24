<script setup lang="ts">
import { onBeforeUnmount, onMounted, watch } from "vue";
import { useRoute } from "vue-router";
import { logout, type SessionUser } from "../api/auth";
import { buildLoginUrl } from "../api/loginRedirect";
import { disableOnThisDevice } from "../api/push";
import type { IconName } from "../icons";
import AgentSelect from "./AgentSelect.vue";
import AppIcon from "./AppIcon.vue";

// 管理画面（HomeSidebar）と同じ導線: PC は常設、スマホは ☰ で開くドロワー。
const open = defineModel<boolean>("open", { default: false });
const props = defineProps<{ user: SessionUser | null }>();

const items: { to: string; icon: IconName; label: string }[] = [
	{ to: "/chat", icon: "chat", label: "チャット" },
	{ to: "/todo", icon: "check_circle", label: "タスク" },
	{ to: "/calendar", icon: "calendar_month", label: "予定" },
	{ to: "/finance", icon: "account_balance_wallet", label: "家計" },
	{ to: "/timeline", icon: "timeline", label: "タイムライン" },
	{ to: "/settings", icon: "settings", label: "設定" },
];

// 画面遷移したらドロワーを閉じる。
const route = useRoute();
watch(
	() => route.fullPath,
	() => {
		open.value = false;
	},
);

async function handleLogout() {
	try {
		// ログアウトした端末に通知が届き続けないよう、先に登録を外す（ログアウト後は API を呼べない）。
		await disableOnThisDevice().catch(() => {});
		await logout();
	} catch {
		// セッションが既に切れている場合でも、ログイン画面へは戻す。
	} finally {
		// 再ログイン後はこの PWA のホームへ戻す（returnTo 無しだと管理画面の Bot 選択へ着地する）。
		window.location.assign(buildLoginUrl("/"));
	}
}

function handleKeydown(event: KeyboardEvent) {
	if (event.key === "Escape") open.value = false;
}
onMounted(() => window.addEventListener("keydown", handleKeydown));
onBeforeUnmount(() => window.removeEventListener("keydown", handleKeydown));
</script>

<template>
  <aside class="sidebar" :class="{ open }">
    <RouterLink class="sidebar-brand" to="/chat">
      <img src="/icons/app-icon.svg" alt="" width="28" height="28" />
      <span>Yuuka</span>
    </RouterLink>

    <AgentSelect @change="open = false" />

    <nav class="sidebar-menu">
      <RouterLink v-for="item in items" :key="item.to" :to="item.to" class="menu-item" exact-active-class="active">
        <AppIcon :name="item.icon" />
        <span>{{ item.label }}</span>
      </RouterLink>
    </nav>

    <div class="user-panel">
      <div class="user-info" :title="props.user?.username">
        <AppIcon name="account_circle" class="account-icon" />
        <span>{{ props.user?.username ?? '' }}</span>
      </div>
      <div class="user-actions">
        <a v-if="props.user?.role === 'admin'" class="icon-button" href="/manage/" title="管理画面" aria-label="管理画面を開く">
          <AppIcon name="admin_panel_settings" />
        </a>
        <button class="icon-button" type="button" title="ログアウト" aria-label="ログアウト" @click="handleLogout">
          <AppIcon name="logout" />
        </button>
      </div>
    </div>
  </aside>
  <button v-if="open" class="sidebar-backdrop" type="button" aria-label="メニューを閉じる" @click="open = false"></button>
</template>

<style scoped>
.sidebar { width: 240px; flex-shrink: 0; position: sticky; top: 0; height: 100dvh; overflow-y: auto; display: flex; flex-direction: column; padding: 20px 14px; background: var(--surface-1); border-right: 1px solid var(--border-divider); }
.sidebar-brand { display: flex; align-items: center; gap: 10px; margin: 0 6px 20px; font-size: 18px; font-weight: 800; letter-spacing: .04em; color: var(--text-high); }
.sidebar-brand img { border-radius: 8px; }
.account-icon { font-size: 22px; }
.sidebar-menu { display: flex; flex-direction: column; gap: 4px; flex-grow: 1; }
.menu-item { display: flex; align-items: center; gap: 12px; padding: 11px 14px; border-radius: 4px; font-size: 14px; font-weight: 500; color: var(--text-medium); }
.menu-item:hover { color: var(--text-high); background: rgba(255,255,255,.04); }
.menu-item.active { color: var(--primary); background: var(--primary-soft); font-weight: 600; }
.user-panel { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-top: 12px; padding-top: 12px; border-top: 1px solid var(--border-divider); }
.user-info { display: flex; align-items: center; gap: 8px; min-width: 0; font-size: 13px; font-weight: 600; color: var(--text-medium); }
.user-info span:last-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.user-actions { display: flex; gap: 4px; flex-shrink: 0; }
.user-actions .icon-button { margin-left: 0; padding: 6px; }
.sidebar-backdrop { display: none; }
@media (max-width: 768px) {
  .sidebar { position: fixed; left: 0; bottom: 0; width: min(280px, 82vw); z-index: 30; transform: translateX(-100%); transition: transform .25s ease; }
  .sidebar.open { transform: translateX(0); box-shadow: 8px 0 32px rgba(0,0,0,.55); }
  .sidebar-backdrop { display: block; position: fixed; inset: 0; z-index: 20; border: 0; padding: 0; background: rgba(0,0,0,.5); }
}
</style>
