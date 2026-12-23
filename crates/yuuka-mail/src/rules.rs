//! 除外ルール。Yuuka の内部だけで使い、Gmail のフィルターは変えない。
//!
//! 優先順位（`priority` の小さい順・同じなら `id` の小さい順）に見て、最初に一致したルールを使う。
//! `skip_ai` は「要約も報告もしない」で、メールは残す。`process` は「後ろのルールに関係なく処理する」。

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 1 つの利用者 × Bot で持てるルールの数。
pub const MAX_RULES: usize = 100;
/// 1 つのルールの条件の数。
const MAX_CONDITIONS: usize = 20;
/// 名前・条件の値の長さ（文字）。
const MAX_NAME_CHARS: usize = 60;
const MAX_VALUE_CHARS: usize = 200;

/// 見る場所。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// 差出人のアドレス（表示名は見ない）。
    From,
    /// 宛先（To・Cc・Delivered-To のどれか）のアドレス。
    To,
    Subject,
    /// メーリングリストの ID（`List-Id`）。
    ListId,
}

/// 比べ方。大文字と小文字は区別しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Equals,
    Contains,
    /// アドレスのドメインが同じか、その下位ドメイン（`From`・`To` だけ）。
    Domain,
}

/// 条件 1 つ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub field: Field,
    pub op: Op,
    pub value: String,
}

/// 条件のまとめ方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchType {
    All,
    Any,
}

impl MatchType {
    /// DB・API での表記。
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Any => "any",
        }
    }
}

/// 一致したときの扱い。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    SkipAi,
    Process,
}

impl Effect {
    /// DB・API での表記。
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::SkipAi => "skip_ai",
            Self::Process => "process",
        }
    }
}

/// 保存前の、検証済みのルールの内容。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuleSpec {
    pub name: String,
    pub enabled: bool,
    pub priority: i64,
    pub effect: Effect,
    pub match_type: MatchType,
    pub conditions: Vec<Condition>,
}

/// 保存済みのルール。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Rule {
    pub id: i64,
    /// 内容を変えるたびに 1 増える（除外したメールに、どの版で除外したかを残す）。
    pub version: i64,
    #[serde(flatten)]
    pub spec: RuleSpec,
}

/// ルールと比べるメールの項目。
#[derive(Debug, Clone, Copy)]
pub struct MailFacts<'a> {
    pub from: Option<&'a str>,
    pub to: &'a [String],
    pub subject: Option<&'a str>,
    pub list_id: Option<&'a str>,
}

/// API の入力。キーが無ければ既定値にする。
#[derive(Debug, Deserialize)]
struct RuleInput {
    name: String,
    #[serde(default = "default_enabled")]
    enabled: bool,
    #[serde(default = "default_priority")]
    priority: i64,
    #[serde(default = "default_effect")]
    effect: Effect,
    #[serde(default = "default_match_type")]
    match_type: MatchType,
    conditions: Vec<Condition>,
}

fn default_enabled() -> bool {
    true
}

fn default_priority() -> i64 {
    100
}

fn default_effect() -> Effect {
    Effect::SkipAi
}

fn default_match_type() -> MatchType {
    MatchType::All
}

impl RuleSpec {
    /// API の入力（`{name, enabled, priority, effect, match_type, conditions}`）を検証する。
    ///
    /// # Errors
    /// 形が違う・条件が空・使えない組み合わせのとき、利用者へ見せる文。
    pub fn from_input(input: &Value) -> Result<Self, String> {
        let input: RuleInput = serde_json::from_value(input.clone())
            .map_err(|_| "ルールの形式が正しくありません。".to_owned())?;
        let name = input.name.trim().to_owned();
        if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
            return Err(format!(
                "ルールの名前は1〜{MAX_NAME_CHARS}文字で指定してください。"
            ));
        }
        if !(0..=10_000).contains(&input.priority) {
            return Err("優先順位は0〜10000で指定してください。".to_owned());
        }
        if input.conditions.is_empty() {
            return Err("条件を1つ以上指定してください。".to_owned());
        }
        if input.conditions.len() > MAX_CONDITIONS {
            return Err(format!("条件は{MAX_CONDITIONS}個までです。"));
        }
        let conditions = input
            .conditions
            .into_iter()
            .map(Condition::validated)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            name,
            enabled: input.enabled,
            priority: input.priority,
            effect: input.effect,
            match_type: input.match_type,
            conditions,
        })
    }

    /// このルールに一致するか。条件が空のルールは何にも一致しない。
    #[must_use]
    pub fn matches(&self, mail: &MailFacts<'_>) -> bool {
        if self.conditions.is_empty() {
            return false;
        }
        match self.match_type {
            MatchType::All => self.conditions.iter().all(|c| c.matches(mail)),
            MatchType::Any => self.conditions.iter().any(|c| c.matches(mail)),
        }
    }
}

impl Condition {
    fn validated(mut self) -> Result<Self, String> {
        self.value = self.value.trim().to_lowercase();
        if self.op == Op::Domain {
            if !matches!(self.field, Field::From | Field::To) {
                return Err("ドメインの条件は差出人・宛先にだけ使えます。".to_owned());
            }
            self.value = self.value.trim_start_matches('@').to_owned();
            if !self.value.contains('.') || self.value.contains(['@', ' ', '/']) {
                return Err("ドメインは example.com の形で指定してください。".to_owned());
            }
        }
        if self.value.is_empty() || self.value.chars().count() > MAX_VALUE_CHARS {
            return Err(format!(
                "条件の値は1〜{MAX_VALUE_CHARS}文字で指定してください。"
            ));
        }
        Ok(self)
    }

    fn matches(&self, mail: &MailFacts<'_>) -> bool {
        match self.field {
            Field::From => self.matches_text(mail.from),
            Field::To => mail
                .to
                .iter()
                .any(|to| self.matches_text(Some(to.as_str()))),
            Field::Subject => self.matches_text(mail.subject),
            Field::ListId => self.matches_text(mail.list_id),
        }
    }

    fn matches_text(&self, text: Option<&str>) -> bool {
        let Some(text) = text.map(str::to_lowercase) else {
            return false;
        };
        match self.op {
            Op::Equals => text.trim() == self.value,
            Op::Contains => text.contains(&self.value),
            // 文字列の末尾だけを比べると notexample.com が example.com に一致するので、区切りも見る。
            Op::Domain => text.rsplit_once('@').is_some_and(|(_, domain)| {
                domain == self.value
                    || domain
                        .strip_suffix(self.value.as_str())
                        .is_some_and(|rest| rest.ends_with('.'))
            }),
        }
    }
}

/// 優先順位の順に並んだ `rules` から、最初に一致した有効なルールを返す。
#[must_use]
pub fn first_match<'r>(rules: &'r [Rule], mail: &MailFacts<'_>) -> Option<&'r Rule> {
    rules
        .iter()
        .find(|rule| rule.spec.enabled && rule.spec.matches(mail))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spec(conditions: Value) -> RuleSpec {
        RuleSpec::from_input(&json!({ "name": "r", "conditions": conditions })).expect("valid")
    }

    fn from(address: &str) -> MailFacts<'_> {
        MailFacts {
            from: Some(address),
            to: &[],
            subject: Some("【お知らせ】Weekly News"),
            list_id: None,
        }
    }

    #[test]
    fn domain_matches_the_domain_and_its_subdomains_only() {
        let rule = spec(json!([{ "field": "from", "op": "domain", "value": "@Example.com" }]));
        assert!(rule.matches(&from("a@example.com")));
        assert!(rule.matches(&from("a@mail.example.com")));
        assert!(!rule.matches(&from("a@notexample.com")));
        assert!(!rule.matches(&from("example.com@evil.test")));
    }

    #[test]
    fn all_and_any_combine_conditions() {
        let conditions = json!([
            { "field": "subject", "op": "contains", "value": "weekly" },
            { "field": "from", "op": "equals", "value": "a@example.com" }
        ]);
        let mut rule = spec(conditions);
        assert!(rule.matches(&from("A@example.com")));
        assert!(!rule.matches(&from("b@example.com")));
        rule.match_type = MatchType::Any;
        assert!(rule.matches(&from("b@example.com")));
        // 項目が無いメールは、その条件に一致しない。
        let list = spec(json!([{ "field": "list_id", "op": "contains", "value": "news" }]));
        assert!(!list.matches(&from("a@example.com")));
    }

    #[test]
    fn first_matching_rule_wins() {
        let rule = |id, enabled, effect, value: &str| Rule {
            id,
            version: 1,
            spec: RuleSpec {
                enabled,
                effect,
                ..spec(json!([{ "field": "from", "op": "contains", "value": value }]))
            },
        };
        let rules = [
            rule(1, false, Effect::SkipAi, "example"),
            rule(2, true, Effect::Process, "boss@"),
            rule(3, true, Effect::SkipAi, "example"),
        ];
        let id = |address| first_match(&rules, &from(address)).map(|r| r.id);
        assert_eq!(id("boss@example.com"), Some(2));
        assert_eq!(id("other@example.com"), Some(3));
        assert_eq!(id("a@x.test"), None);
    }

    #[test]
    fn bad_rules_are_rejected() {
        for (conditions, why) in [
            (json!([]), "空の条件"),
            (
                json!([{ "field": "body", "op": "contains", "value": "x" }]),
                "知らない項目",
            ),
            (
                json!([{ "field": "from", "op": "regex", "value": "x" }]),
                "知らない比べ方",
            ),
            (
                json!([{ "field": "subject", "op": "domain", "value": "example.com" }]),
                "件名にドメイン",
            ),
            (
                json!([{ "field": "from", "op": "contains", "value": "  " }]),
                "空の値",
            ),
        ] {
            let input = json!({ "name": "r", "conditions": conditions });
            assert!(RuleSpec::from_input(&input).is_err(), "{why}");
        }
        assert!(RuleSpec::from_input(&json!({
            "name": " ",
            "conditions": [{ "field": "from", "op": "contains", "value": "x" }]
        }))
        .is_err());
    }
}
