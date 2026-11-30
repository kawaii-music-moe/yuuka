<script lang="ts">
// ? アイコンのヘルプ。ホバーで説明を出し、クリックで開いたままにできる。
// 吹き出しは body 直下へ出して position: fixed で重ねる（カードの overflow / transform や
// サイドバーの重なり順に負けて後ろへ回らないようにするため）。
import type { Snippet } from "svelte";
import { portal } from "$lib/actions/portal";

interface Props {
	id: string;
	/** 説明文（アイコンなどを混ぜるときは children で渡す） */
	text?: string;
	children?: Snippet;
	label?: string;
	/** 吹き出しの寄せ方（右端に置くときは "end"）。画面端では自動で内側へ収める */
	align?: "center" | "end";
}
let {
	id,
	text = "",
	label = "説明",
	align = "center",
	children,
}: Props = $props();

const GAP = 6;
const MARGIN = 8;

let pinned = $state(false);
let hovered = $state(false);
let button = $state<HTMLButtonElement>();
let tip = $state<HTMLSpanElement>();
let tipStyle = $state("");
const visible = $derived(pinned || hovered);

// 開くたびにトリガーの位置から置き直す。上に入らなければ下へ、左右は画面内へ収める。
function place(): void {
	if (!button || !tip) return;
	const rect = button.getBoundingClientRect();
	const w = tip.offsetWidth;
	const h = tip.offsetHeight;
	let left =
		align === "end" ? rect.right - w : rect.left + rect.width / 2 - w / 2;
	left = Math.max(MARGIN, Math.min(left, window.innerWidth - w - MARGIN));
	let top = rect.top - h - GAP;
	if (top < MARGIN) top = rect.bottom + GAP;
	tipStyle = `top: ${top}px; left: ${left}px;`;
}

$effect(() => {
	if (!visible) return;
	place();
	const update = () => place();
	window.addEventListener("scroll", update, true);
	window.addEventListener("resize", update);
	return () => {
		window.removeEventListener("scroll", update, true);
		window.removeEventListener("resize", update);
	};
});
</script>

<span
	class="help"
	role="presentation"
	onmouseenter={() => (hovered = true)}
	onmouseleave={() => (hovered = false)}
>
	<button
		type="button"
		class="help-button"
		aria-label={label}
		aria-describedby={id}
		aria-expanded={pinned}
		bind:this={button}
		onclick={() => (pinned = !pinned)}
		onblur={() => (pinned = false)}
	>
		<span class="material-symbols-outlined" aria-hidden="true">help</span>
	</button>
	<span
		{id}
		role="tooltip"
		class="help-tip"
		class:open={visible}
		style={tipStyle}
		bind:this={tip}
		use:portal>{#if children}{@render children()}{:else}{text}{/if}</span
	>
</span>

<style>
	.help {
		position: relative;
		display: flex;
	}
	.help-button {
		display: flex;
		align-items: center;
		padding: 0;
		border: 0;
		background: transparent;
		color: var(--text-secondary);
		cursor: pointer;
	}
	.help-button .material-symbols-outlined {
		font-size: 20px;
		line-height: 1;
	}
	/* body 直下。位置は place() が style で与える。モーダル（z-index: 10000）より上に出す */
	.help-tip {
		position: fixed;
		top: 0;
		left: 0;
		z-index: 10002;
		width: max-content;
		max-width: min(320px, calc(100vw - 16px));
		padding: 6px 10px;
		font-size: 0.8rem;
		font-weight: 400;
		line-height: 1.6;
		color: var(--text-primary);
		background: var(--surface-1dp);
		border: 1px solid var(--border-divider);
		border-radius: 6px;
		box-shadow: 0 6px 18px rgba(0, 0, 0, 0.18);
		opacity: 0;
		visibility: hidden;
		pointer-events: none;
		transition: opacity 0.15s ease;
	}
	.help-tip.open {
		opacity: 1;
		visibility: visible;
	}
</style>
