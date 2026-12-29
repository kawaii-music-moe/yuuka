// 画面で使うアイコン（Material Symbols）の一覧。フォントはここにあるものだけを読み込む（全部入りは約 725 KB、
// 絞ると約 12 KB）。`AppIcon` などの引数はこの一覧の型なので、足し忘れは型検査（`npm run check`）で止まる。

/** アルファベット順。名前は https://fonts.google.com/icons にあるもの。 */
export const ICON_NAMES = [
	"account_balance_wallet",
	"account_circle",
	"add",
	"add_circle",
	"admin_panel_settings",
	"archive",
	"arrow_back",
	"arrow_drop_down",
	"calendar_month",
	"chat",
	"check_box",
	"check_box_outline_blank",
	"check_circle",
	"checklist",
	"chevron_left",
	"chevron_right",
	"close",
	"delete",
	"description",
	"download",
	"downloading",
	"edit_note",
	"event",
	"expand_more",
	"graphic_eq",
	"image",
	"info",
	"logout",
	"menu",
	"mic",
	"more_horiz",
	"movie",
	"music_note",
	"payments",
	"person",
	"photo_camera",
	"photo_library",
	"place",
	"play_arrow",
	"receipt_long",
	"record_voice_over",
	"refresh",
	"reply",
	"self_improvement",
	"send",
	"settings",
	"smart_toy",
	"stop",
	"timeline",
	"train",
	"tune",
] as const;

export type IconName = (typeof ICON_NAMES)[number];

/** `display=block` は、フォントが届くまで `calendar_month` のような名前を文字のまま見せないため。 */
export const ICON_FONT_URL = `https://fonts.googleapis.com/css2?family=Material+Symbols+Outlined:opsz,wght,FILL,GRAD@20..48,400,0,0&icon_names=${ICON_NAMES.join(",")}&display=block`;

const PLACEHOLDER = "%ICON_FONT_URL%";

/** index.html に、アイコンのフォントの読み込み先を埋める（vite.config.ts が使う）。 */
export function insertIconFontUrl(html: string): string {
	if (!html.includes(PLACEHOLDER))
		throw new Error(`index.html に ${PLACEHOLDER} が見つからない`);
	return html.replace(PLACEHOLDER, ICON_FONT_URL);
}
