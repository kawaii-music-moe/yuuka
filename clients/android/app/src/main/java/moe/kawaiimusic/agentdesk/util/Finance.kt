package moe.kawaiimusic.agentdesk.util

import moe.kawaiimusic.agentdesk.data.ReceiptDraft
import moe.kawaiimusic.agentdesk.data.TransactionInput
import moe.kawaiimusic.agentdesk.data.TransactionKind

// 家計画面の入力まわり（clients/pwa/src/utils/finance.ts と同じ）。

/** 家計簿のカテゴリ選択肢（管理画面の EXPENSE_CATEGORIES と同じ）。 */
val EXPENSE_CATEGORIES = listOf("食費", "日用品", "交通費", "光熱費", "通信費", "医療費", "娯楽", "衣服", "その他")
private const val FALLBACK_CATEGORY = "その他"

/** 空のフォーム。`today` は `YYYY-MM-DD`（ローカル日付）。 */
fun emptyTransactionForm(today: String) = TransactionInput(
    date = today,
    category = EXPENSE_CATEGORIES.first(),
    description = "",
    amount = 0,
    kind = TransactionKind.Expense,
)

/** レシートの読み取り結果をフォームへ入れる。読み取れなかった日付は今の値のまま、金額は 0 にする。 */
fun applyReceiptDraft(current: TransactionInput, draft: ReceiptDraft) = TransactionInput(
    kind = draft.kind,
    date = draft.date ?: current.date,
    category = if (draft.category in EXPENSE_CATEGORIES) draft.category else FALLBACK_CATEGORY,
    description = draft.description,
    amount = draft.amount?.let { Math.round(it) } ?: 0L,
)

/** 入力不足の案内（無ければ空）。 */
fun transactionFormErrors(form: TransactionInput): List<String> = listOfNotNull(
    "日付を入力してください。".takeIf { form.date.isEmpty() },
    "カテゴリを選択してください。".takeIf { form.category.isEmpty() },
    "内容を入力してください。".takeIf { form.description.isBlank() },
    "金額は 1 円以上で入力してください。".takeIf { form.amount <= 0 },
)
