package moe.kawaiimusic.agentdesk.util

import moe.kawaiimusic.agentdesk.data.ReceiptDraft
import moe.kawaiimusic.agentdesk.data.TransactionKind
import org.junit.Assert.assertEquals
import org.junit.Test

// clients/pwa/src/utils/finance.test.ts と同じ確認。
class FinanceTest {
    @Test
    fun receiptDraftFillsTheFormAndFallsBackForUnknownValues() {
        val current = emptyTransactionForm("2026-09-24")
        val filled = applyReceiptDraft(current, ReceiptDraft(date = null, kind = TransactionKind.Expense, category = "謎", description = "コンビニ", amount = 498.0))
        assertEquals("2026-09-24", filled.date)
        assertEquals("その他", filled.category)
        assertEquals("コンビニ", filled.description)
        assertEquals(498L, filled.amount)

        val unread = applyReceiptDraft(current, ReceiptDraft(date = "2026-09-20", category = "食費", amount = null))
        assertEquals("2026-09-20", unread.date)
        assertEquals("食費", unread.category)
        assertEquals(0L, unread.amount)
    }

    @Test
    fun formErrorsListEveryMissingField() {
        assertEquals(
            listOf("内容を入力してください。", "金額は 1 円以上で入力してください。"),
            transactionFormErrors(emptyTransactionForm("2026-09-24")),
        )
        assertEquals(emptyList<String>(), transactionFormErrors(emptyTransactionForm("2026-09-24").copy(description = "昼食", amount = 900)))
    }
}
