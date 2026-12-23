// 規約・プライバシーポリシーのリンク先（TERMS_URL / PRIVACY_POLICY_URL）と連絡先の扱い。
import { withBasePath } from "./router";

/** 組み込みページのパス（アプリ相対）。 */
export type LegalPath = "/terms" | "/privacy";

/**
 * 運営者が用意したページの URL。未設定・組み込みページ自身・http(s) 以外なら null（組み込みを使う）。
 * 組み込みページを指す絶対 URL も null にして、自分自身への転送を繰り返さないようにする。
 */
export function externalLegalUrl(
	url: string,
	builtin: LegalPath,
	origin: string,
): string | null {
	const value = url.trim();
	if (!value) return null;
	let parsed: URL;
	try {
		parsed = new URL(value, origin);
	} catch {
		return null;
	}
	if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
	const path = parsed.pathname.replace(/\/+$/, "");
	if (
		parsed.origin === origin &&
		(path === builtin || path === withBasePath(builtin))
	)
		return null;
	return parsed.href;
}

/** 連絡先が URL かメールアドレスならリンク先を返す。それ以外は null（文字のまま出す）。 */
export function contactHref(contact: string): string | null {
	const value = contact.trim();
	if (/^https?:\/\/\S+$/i.test(value)) return value;
	if (/^[^\s@:/?]+@[^\s@:/?]+$/.test(value)) return `mailto:${value}`;
	return null;
}
