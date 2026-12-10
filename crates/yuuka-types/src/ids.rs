//! ID 文字列の書式（Bot 作成・パッケージ取り込み・サルベージで共用）。

/// 16 バイトの乱数から `bot_<UUID v4>` 形式の Bot ID を作る（Node `bot_${crypto.randomUUID()}`）。
///
/// version（4）と variant（RFC 4122 の `10`）のビットはここで立てる。乱数の取得と失敗時の扱いは
/// 呼び出し側に任せる。
#[must_use]
pub fn bot_id_from_random(mut bytes: [u8; 16]) -> String {
    bytes[6] = (bytes[6] & 0x0f) | 0x40; // version 4
    bytes[8] = (bytes[8] & 0x3f) | 0x80; // variant 10
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "bot_{}-{}-{}-{}-{}",
        hex.get(0..8).unwrap_or_default(),
        hex.get(8..12).unwrap_or_default(),
        hex.get(12..16).unwrap_or_default(),
        hex.get(16..20).unwrap_or_default(),
        hex.get(20..32).unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::bot_id_from_random;

    #[test]
    fn formats_uuid_v4_with_bot_prefix() {
        let id = bot_id_from_random([0xff; 16]);
        assert_eq!(id, "bot_ffffffff-ffff-4fff-bfff-ffffffffffff");
        let id = bot_id_from_random([0; 16]);
        assert_eq!(id, "bot_00000000-0000-4000-8000-000000000000");
    }
}
