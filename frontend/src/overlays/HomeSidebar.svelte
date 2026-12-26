<script lang="ts">
// ─────────────────────────────────────────────────────────────────────────
// HomeSidebar — 管理ポータル（Bot 一覧 / あなたの設定 / 連携サービス / 管理者設定）
// 共通の左サイドバー。BotSelection と ManagementOverlayShell の両方から使い、
// どの画面からでも同じ導線で行き来できるようにする。
//
// - 選択中の項目は currentRoute から判定（呼び出し側で指定不要）。
// - PC は常設、スマホはドロワー（open を親と bind して ☰ で開閉。BotShell と同規約）。
// ─────────────────────────────────────────────────────────────────────────

import { Icon } from "$lib/components/ui";
import { currentRoute, navigateTo, withBasePath } from "$lib/router";
import { isAdmin } from "$lib/stores/session";
import SidebarUserPanel from "./SidebarUserPanel.svelte";

interface Props {
	/** スマホ用ドロワーの開閉状態 */
	open?: boolean;
}
let { open = $bindable(false) }: Props = $props();

const items = $derived([
	{ path: "/", icon: "home", label: "ホーム（Bot一覧）" },
	{ path: "/account", icon: "manage_accounts", label: "あなたの設定" },
	{ path: "/integrated", icon: "hub", label: "連携サービス" },
	...($isAdmin
		? [{ path: "/admin", icon: "admin_panel_settings", label: "管理者設定" }]
		: []),
]);

function isActive(path: string): boolean {
	if (path === "/")
		return !items.some(
			(i) => i.path !== "/" && $currentRoute.startsWith(i.path),
		);
	return $currentRoute.startsWith(path);
}

function go(path: string): void {
	open = false;
	if ($currentRoute !== path) navigateTo(path);
}
</script>

<svelte:window
	onkeydown={(e) => {
		if (e.key === "Escape") open = false;
	}}
/>

<!-- サイドバー（PC 常設 / スマホはドロワー。BotShell と同じ構造・クラスを流用） -->
<aside class="sidebar" class:open>
	<div class="home-nav-brand home-sidebar-brand">
		<img class="home-nav-logo" src={withBasePath("/icons/app-icon.svg")} alt="" width="28" height="28" />
		<span class="home-nav-title">Yuuka</span>
	</div>

	<nav class="sidebar-menu">
		{#each items as item (item.path)}
			<button
				type="button"
				class="menu-item"
				class:active={isActive(item.path)}
				aria-current={isActive(item.path) ? "page" : undefined}
				onclick={() => go(item.path)}
			>
				<Icon name={item.icon} class="menu-icon-symbol" />
				<span class="menu-text">{item.label}</span>
			</button>
		{/each}
	</nav>

	<SidebarUserPanel />
</aside>

<!-- ドロワー背面オーバーレイ（スマホのみ） -->
{#if open}
	<button
		type="button"
		class="sidebar-backdrop"
		aria-label="メニューを閉じる"
		onclick={() => (open = false)}
	></button>
{/if}

<style>
	.menu-item {
		background: none;
		border: none;
		width: 100%;
		cursor: pointer;
		font: inherit;
		text-align: left;
	}
	/* サイドバー内ブランド行 */
	.home-sidebar-brand {
		margin: 0 6px 20px;
	}
	.home-sidebar-brand :global(.home-nav-title) {
		font-size: 18px;
		letter-spacing: 0.04em;
		text-transform: none;
	}
</style>
