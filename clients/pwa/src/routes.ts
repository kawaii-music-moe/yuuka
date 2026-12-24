import type { RouteRecordRaw } from "vue-router";

/**
 * 画面の一覧。URL を直接開いたときと再読み込みでは、サーバーが一覧（`PWA_SHELL_ROUTES`・
 * `crates/yuuka-web/src/static_files.rs`）にあるパスにだけこのアプリを返す。画面を足したら、そちらにも足す
 * （`routes.test.ts` が食い違いを見つける）。一覧に無い URL はサーバーが 404 を返すので、
 * 「見つからない」用の画面は置かない。
 */
export const routes: RouteRecordRaw[] = [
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
];
