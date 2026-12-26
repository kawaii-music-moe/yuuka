<script setup lang="ts">
import { onMounted, ref } from "vue";
import { getCurrentUser, type SessionUser } from "./api/auth";
import { buildLoginUrl, currentReturnTo } from "./api/loginRedirect";
import { releaseUnregisteredSubscription } from "./api/push";
import AppShell from "./components/AppShell.vue";
import UiButton from "./components/UiButton.vue";

const checkingSession = ref(true);
const authenticated = ref(false);
const sessionError = ref(false);
const user = ref<SessionUser | null>(null);

async function checkSession() {
	checkingSession.value = true;
	sessionError.value = false;
	try {
		user.value = await getCurrentUser();
	} catch {
		// `getCurrentUser` は 401 のみ null に丸める。404/500/ネットワークエラー等はここまで
		// 例外が伝播するため、捕まえないと `checkingSession` が false にならず「Loading…」のまま
		// 固まってしまう（issue #47）。
		sessionError.value = true;
		checkingSession.value = false;
		return;
	}
	authenticated.value = Boolean(user.value);
	if (!authenticated.value) {
		// 共有ログインは管理画面 SPA（`/manage/login`）。ログイン後は returnTo（この PWA 上の現在位置）へ戻る。
		window.location.replace(buildLoginUrl(currentReturnTo(window.location)));
		return;
	}
	checkingSession.value = false;
	// 前にこのブラウザを使った別の利用者の通知が届き続けないようにする。失敗しても画面は使える。
	releaseUnregisteredSubscription().catch(() => {});
}

onMounted(checkSession);
</script>

<template>
  <div v-if="checkingSession" class="session-loading">読み込み中…</div>
  <div v-else-if="sessionError" class="session-loading session-error">
    <p>セッションを確認できませんでした。</p>
    <UiButton variant="secondary" @click="checkSession">再試行</UiButton>
  </div>
  <AppShell v-else-if="authenticated" :user="user"><RouterView /></AppShell>
</template>

<style scoped>
.session-loading { min-height: 100dvh; display: grid; place-items: center; background: #121212; color: #a1a1aa; }
.session-error { gap: 16px; text-align: center; }
.session-error p { margin: 0; }
</style>
