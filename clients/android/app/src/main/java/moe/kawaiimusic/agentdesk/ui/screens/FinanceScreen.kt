package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowRight
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.LocalDate
import java.time.YearMonth
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.FinanceSummary
import moe.kawaiimusic.agentdesk.data.Transaction
import moe.kawaiimusic.agentdesk.data.TransactionInput
import moe.kawaiimusic.agentdesk.data.TransactionKind
import moe.kawaiimusic.agentdesk.ui.components.AlertModal
import moe.kawaiimusic.agentdesk.ui.components.DateField
import moe.kawaiimusic.agentdesk.ui.components.Divider
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.PageTitle
import moe.kawaiimusic.agentdesk.ui.components.SectionTitle
import moe.kawaiimusic.agentdesk.ui.components.SelectField
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.EXPENSE_CATEGORIES
import moe.kawaiimusic.agentdesk.util.applyReceiptDraft
import moe.kawaiimusic.agentdesk.util.attempt
import moe.kawaiimusic.agentdesk.util.localDateKey
import moe.kawaiimusic.agentdesk.util.localMonthKey
import moe.kawaiimusic.agentdesk.util.monthLabel
import moe.kawaiimusic.agentdesk.util.transactionFormErrors
import moe.kawaiimusic.agentdesk.util.yen

private fun kindLabel(kind: TransactionKind) = if (kind == TransactionKind.Income) "収入" else "支出"

@Composable
fun FinanceScreen(gateway: AgentGateway) {
    var month by rememberSaveable { mutableStateOf(YearMonth.now()) }
    var summary by remember { mutableStateOf<FinanceSummary?>(null) }
    var transactions by remember { mutableStateOf<List<Transaction>>(emptyList()) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf("") }
    var addError by remember { mutableStateOf("") }
    var validationError by remember { mutableStateOf("") }
    var reload by remember { mutableIntStateOf(0) }
    // レシートの読み取り結果をフォームに入れた状態か（登録したら解除する）。
    var receiptFilled by remember { mutableStateOf(false) }

    var kind by rememberSaveable { mutableStateOf(TransactionKind.Expense) }
    var date by rememberSaveable { mutableStateOf(localDateKey(LocalDate.now())) }
    var category by rememberSaveable { mutableStateOf(EXPENSE_CATEGORIES.first()) }
    var description by rememberSaveable { mutableStateOf("") }
    var amountText by rememberSaveable { mutableStateOf("") }
    val scope = rememberCoroutineScope()

    LaunchedEffect(month, reload) {
        loading = true
        try {
            attempt(onFailure = { error = "家計データを取得できません。" }) {
                coroutineScope {
                    val key = localMonthKey(month)
                    val s = async { gateway.getFinanceSummary(key) }
                    val t = async { gateway.listTransactions(key) }
                    summary = s.await()
                    transactions = t.await()
                }
            }
        } finally {
            loading = false
        }
    }

    fun add() {
        val form = TransactionInput(date, category, description, amountText.toLongOrNull() ?: 0L, kind)
        val errors = transactionFormErrors(form)
        if (errors.isNotEmpty()) {
            validationError = errors.joinToString("\n")
            return
        }
        addError = ""
        scope.launch {
            attempt(onFailure = { addError = "取引を登録できませんでした。もう一度お試しください。" }) {
                gateway.createTransaction(form)
                reload++
                description = ""
                amountText = ""
                receiptFilled = false
            }
        }
    }

    ScreenColumn {
        PageTitle("家計", "収支を記録し、月ごとの傾向を把握します") {
            // PWA の `<input type="month">` 相当。
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { month = month.minusMonths(1) }) { Icon(Icons.AutoMirrored.Outlined.KeyboardArrowLeft, contentDescription = "前月") }
                Text(monthLabel(month), fontSize = 13.sp)
                IconButton(onClick = { month = month.plusMonths(1) }) { Icon(Icons.AutoMirrored.Outlined.KeyboardArrowRight, contentDescription = "次月") }
            }
        }
        PageState(loading && summary == null, error)
        val s = summary ?: return@ScreenColumn

        Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min).border(1.dp, AgentColors.Line)) {
            SummaryCell("収入", yen(s.income), MaterialTheme.colorScheme.primary, Modifier.weight(1f))
            VerticalDivider(Modifier.fillMaxHeight(), color = AgentColors.Line)
            SummaryCell("支出", yen(s.expense), AgentColors.Expense, Modifier.weight(1f))
            VerticalDivider(Modifier.fillMaxHeight(), color = AgentColors.Line)
            SummaryCell("差引", yen(s.balance), AgentColors.TextHigh, Modifier.weight(1f))
        }

        // 読み取った内容はフォームに入れるだけ。ユーザーが確認・修正してから「登録」する。
        ReceiptScanner(gateway, receiptFilled) { draft ->
            val filled = applyReceiptDraft(TransactionInput(date, category, description, amountText.toLongOrNull() ?: 0L, kind), draft)
            kind = filled.kind
            date = filled.date
            category = filled.category
            description = filled.description
            amountText = if (filled.amount > 0) filled.amount.toString() else ""
            receiptFilled = true
        }

        Column(
            Modifier
                .padding(vertical = 24.dp)
                .fillMaxWidth()
                .border(1.dp, AgentColors.Line, RoundedCornerShape(4.dp))
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text("取引を追加", fontSize = 14.sp, fontWeight = FontWeight.Bold)
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                SelectField("種別", kind, listOf(TransactionKind.Expense, TransactionKind.Income), { kind = it }, Modifier.weight(1f), ::kindLabel)
                DateField("日付", date, { date = it }, Modifier.weight(1f))
            }
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                SelectField("カテゴリ", category, EXPENSE_CATEGORIES, { category = it }, Modifier.weight(1f))
                OutlinedTextField(
                    amountText,
                    { v -> amountText = v.filter(Char::isDigit) },
                    label = { Text("金額") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    modifier = Modifier.weight(1f),
                )
            }
            OutlinedTextField(description, { description = it }, label = { Text("内容") }, placeholder = { Text("例: 昼食") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            Button(onClick = ::add, modifier = Modifier.fillMaxWidth()) { Text("登録") }
            ErrorText(addError)
        }

        SectionTitle("直近の履歴")
        Divider()
        transactions.forEach { item ->
            Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 13.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Text(item.date.drop(5).replaceFirst('-', '/'), fontSize = 12.sp, color = AgentColors.TextMedium, modifier = Modifier.width(38.dp))
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    Text(item.description, fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    Text(item.category, fontSize = 12.sp, color = AgentColors.TextMedium)
                }
                val income = item.kind == TransactionKind.Income
                Text(
                    "${if (income) "+" else "-"}${yen(item.amount)}",
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Bold,
                    color = if (income) MaterialTheme.colorScheme.primary else AgentColors.Expense,
                )
            }
            Divider()
        }
    }
    AlertModal(validationError, onDismiss = { validationError = "" })
}

@Composable
private fun SummaryCell(label: String, value: String, color: Color, modifier: Modifier) {
    Column(modifier.padding(14.dp)) {
        Text(label, fontSize = 12.sp, color = AgentColors.TextMedium)
        Text(value, fontSize = 16.sp, fontWeight = FontWeight.Bold, color = color)
    }
}
