import { createRouter, createWebHistory } from "vue-router";
import { selectKnownAgent } from "./api/agents";

const router = createRouter({
	history: createWebHistory(import.meta.env.BASE_URL),
	routes: [
		// ホーム画面は置かず、開いたらチャットを出す（ログイン後の戻り先 `/` もここに着く）。
		{ path: "/", redirect: "/chat" },
		{
			path: "/todo",
			component: () => import("./pages/TodoPage.vue"),
			meta: { title: "タスク" },
		},
		{
			path: "/calendar",
			component: () => import("./pages/CalendarPage.vue"),
			meta: { title: "カレンダー" },
		},
		{
			path: "/finance",
			component: () => import("./pages/FinancePage.vue"),
			meta: { title: "家計" },
		},
		{
			path: "/timeline",
			component: () => import("./pages/TimelinePage.vue"),
			meta: { title: "デイリータイムライン" },
		},
		// 共有ノート（メニューには出さず、設定とチャットの「共有ノート」から開く）。
		{
			path: "/notes",
			component: () => import("./pages/NotesPage.vue"),
			meta: { title: "共有ノート" },
		},
		{
			path: "/chat",
			component: () => import("./pages/ChatPage.vue"),
			meta: { title: "チャット" },
		},
		// 過去の会話（日付を選んで読むだけ）。チャット欄は毎日 0 時に空になるので、前の日の発言はここで読む。
		// ヘッダー右端のアーカイブのアイコンから開く（メニューには出さない）。
		{
			path: "/chat/archive",
			component: () => import("./pages/ChatArchivePage.vue"),
			meta: { title: "過去の会話" },
		},
		// 音声で話す画面（読み上げ・ハンズフリー）。いい形が決まるまでメニューからは外しているが、処理は残してある。
		// 音声入力はチャットの入力欄のマイクに統合した（文字起こしして、そのままチャットとして送る）。
		{
			path: "/voice",
			component: () => import("./pages/VoicePage.vue"),
			meta: { title: "音声で話す" },
		},
		{
			path: "/settings",
			component: () => import("./pages/SettingsPage.vue"),
			meta: { title: "設定" },
		},
	],
});

// 通知から開いたとき（`/chat?agent=<Bot の ID>`）は、その通知を出したエージェントに切り替える。
router.beforeEach((to) => {
	const { agent, ...query } = to.query;
	if (agent === undefined) return true;
	if (typeof agent === "string") selectKnownAgent(agent);
	return { path: to.path, query, replace: true };
});

export default router;
