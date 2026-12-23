/** 一度に `String.fromCharCode` へ渡すバイト数。引数が多すぎると例外になるので区切る。 */
const CHUNK_BYTES = 0x8000;

/** バイト列を base64 にする。 */
export function toBase64(bytes: Uint8Array): string {
	let binary = "";
	for (let i = 0; i < bytes.length; i += CHUNK_BYTES)
		binary += String.fromCharCode(...bytes.subarray(i, i + CHUNK_BYTES));
	return btoa(binary);
}
