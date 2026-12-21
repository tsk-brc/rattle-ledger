use http::{param, Params, Request, Response, Router};
use json::{object, Value};
use ledger::{Account, Book, Date, Entry, Kind, Line, MAX_AMOUNT, MAX_LINES};
use store::Event;
use crate::State;

pub fn routes(router: &mut Router<State>) {
    router.get("/api/health", health);
    router.get("/api/accounts", list_accounts);
    router.post("/api/accounts", create_account);
    router.get("/api/entries", list_entries);
    router.post("/api/entries", create_entry);
    router.post("/api/entries/:id/reverse", reverse_entry);
    router.get("/api/summary", summary);
    router.get("/api/trial-balance", trial_balance);
}

fn error(status: u16, message: &str) -> Response {
    Response::json(status, object(vec![("error", message.into())]).to_json())
}

fn ok(status: u16, value: Value) -> Response {
    Response::json(status, value.to_json())
}

fn parse_body(request: &Request) -> Result<Value, Response> {
    let text = match request.body_text() {
        Some(text) => text,
        None => return Err(error(400, "本文がUTF-8ではありません")),
    };
    match json::parse(text) {
        Ok(value) => Ok(value),
        Err(e) => Err(error(400, &e.to_string())),
    }
}

fn parse_date(value: Option<&Value>) -> Result<Date, Response> {
    match value.and_then(Value::as_str).and_then(Date::parse) {
        Some(date) => Ok(date),
        None => Err(error(422, "日付はYYYY-MM-DDの形で入力してください")),
    }
}

fn amount(value: Option<&Value>, row: usize) -> Result<u64, Response> {
    match value {
        None => Ok(0),
        Some(item) if item.is_null() => Ok(0),
        Some(item) => match item.as_i64() {
            Some(number) if number >= 0 && (number as u64) <= MAX_AMOUNT => Ok(number as u64),
            _ => Err(error(422, &format!("{row}行目の金額は0以上{MAX_AMOUNT}以下の整数で入力してください"))),
        },
    }
}

fn parse_lines(body: &Value) -> Result<Vec<Line>, Response> {
    let items = match body.get("lines").and_then(Value::as_array) {
        Some(items) => items,
        None => return Err(error(422, "linesは配列で送ってください")),
    };
    if items.len() > MAX_LINES {
        return Err(error(422, &format!("仕訳は{MAX_LINES}行までです")));
    }
    let mut lines = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let row = index + 1;
        let account = match item.get("account").and_then(Value::as_i64) {
            Some(id) if id > 0 && id <= u32::MAX as i64 => id as u32,
            _ => return Err(error(422, &format!("{row}行目の科目を選んでください"))),
        };
        lines.push(Line {
            account,
            debit: amount(item.get("debit"), row)?,
            credit: amount(item.get("credit"), row)?,
        });
    }
    Ok(lines)
}

fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Asset => "資産",
        Kind::Liability => "負債",
        Kind::Equity => "純資産",
        Kind::Income => "収益",
        Kind::Expense => "費用",
    }
}

fn to_i64(amount: u64) -> i64 {
    amount.min(i64::MAX as u64) as i64
}

fn account_json(account: &Account, balance: i64) -> Value {
    object(vec![
        ("id", account.id.into()),
        ("name", account.name.as_str().into()),
        ("kind", account.kind.code().into()),
        ("kind_label", kind_label(account.kind).into()),
        ("balance", balance.into()),
    ])
}

fn entry_json(book: &Book, entry: &Entry) -> Value {
    let mut lines = Vec::new();
    for line in &entry.lines {
        let name = match book.account(line.account) {
            Some(account) => account.name.as_str(),
            None => "",
        };
        lines.push(object(vec![
            ("account", line.account.into()),
            ("account_name", name.into()),
            ("debit", to_i64(line.debit).into()),
            ("credit", to_i64(line.credit).into()),
        ]));
    }
    let optional = |id: Option<u32>| match id {
        Some(id) => Value::from(id),
        None => Value::Null,
    };
    object(vec![
        ("id", entry.id.into()),
        ("date", entry.date.to_string().into()),
        ("memo", entry.memo.as_str().into()),
        ("total", to_i64(entry.total()).into()),
        ("lines", Value::Array(lines)),
        ("reverses", optional(entry.reverses)),
        ("reversed_by", optional(book.reversal_of(entry.id))),
    ])
}

fn month_query(request: &Request) -> Result<Option<String>, Response> {
    match request.query_param("month") {
        None | Some("") => Ok(None),
        Some(month) => match Date::parse(&format!("{month}-01")) {
            Some(_) => Ok(Some(month.to_string())),
            None => Err(error(422, "monthはYYYY-MMの形で指定してください")),
        },
    }
}

fn health(_: &State, _: &Request, _: &Params) -> Response {
    ok(200, object(vec![("status", "ok".into())]))
}

fn list_accounts(state: &State, _: &Request, _: &Params) -> Response {
    let app = state.app.lock().unwrap();
    let balances = app.book.balances(None);
    let mut items = Vec::new();
    for (account, balance) in app.book.accounts().iter().zip(balances.iter()) {
        items.push(account_json(account, balance.amount(account.kind)));
    }
    ok(200, Value::Array(items))
}

fn create_account(state: &State, request: &Request, _: &Params) -> Response {
    let body = match parse_body(request) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let name = body.get("name").and_then(Value::as_str).unwrap_or("");
    let kind = match body
        .get("kind")
        .and_then(Value::as_str)
        .and_then(Kind::parse)
    {
        Some(kind) => kind,
        None => return error(422, "種類を選んでください"),
    };
    let mut app = state.app.lock().unwrap();
    let account = match app.book.draft_account(name, kind) {
        Ok(account) => account,
        Err(e) => return error(422, &e.to_string()),
    };
    if let Err(e) = app.store.append(&Event::AccountOpened(account.clone())) {
        return error(500, &format!("保存に失敗しました: {e}"));
    }
    app.book.add_account(account.clone());
    ok(201, account_json(&account, 0))
}

fn list_entries(state: &State, request: &Request, _: &Params) -> Response {
    let month = match month_query(request) {
        Ok(month) => month,
        Err(response) => return response,
    };
    let account = match request.query_param("account") {
        None | Some("") => None,
        Some(text) => match text.parse::<u32>() {
            Ok(id) => Some(id),
            Err(_) => return error(422, "accountは科目のidで指定してください"),
        },
    };
    let app = state.app.lock().unwrap();
    let mut items = Vec::new();
    for entry in app.book.entries().iter().rev() {
        if let Some(month) = &month {
            if &entry.date.month_key() != month {
                continue;
            }
        }
        if let Some(id) = account {
            if !entry.lines.iter().any(|line| line.account == id) {
                continue;
            }
        }
        items.push(entry);
    }
    items.sort_by(|a, b| b.date.cmp(&a.date).then(b.id.cmp(&a.id)));
    let mut values = Vec::new();
    for entry in items {
        values.push(entry_json(&app.book, entry));
    }
    ok(200, Value::Array(values))
}

fn create_entry(state: &State, request: &Request, _: &Params) -> Response {
    let body = match parse_body(request) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let date = match parse_date(body.get("date")) {
        Ok(date) => date,
        Err(response) => return response,
    };
    let memo = body.get("memo").and_then(Value::as_str).unwrap_or("");
    let lines = match parse_lines(&body) {
        Ok(lines) => lines,
        Err(response) => return response,
    };
    let mut app = state.app.lock().unwrap();
    let entry = match app.book.draft_entry(date, memo, lines) {
        Ok(entry) => entry,
        Err(e) => return error(422, &e.to_string()),
    };
    commit(&mut app, entry)
}

fn reverse_entry(state: &State, request: &Request, params: &Params) -> Response {
    let id = match param(params, "id").and_then(|text| text.parse::<u32>().ok()) {
        Some(id) => id,
        None => return error(404, "仕訳が見つかりません"),
    };
    let body = match parse_body(request) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let date = match parse_date(body.get("date")) {
        Ok(date) => date,
        Err(response) => return response,
    };
    let mut app = state.app.lock().unwrap();
    let entry = match app.book.draft_reversal(id, date) {
        Ok(entry) => entry,
        Err(e) => return error(422, &e.to_string()),
    };
    commit(&mut app, entry)
}

/// ログへの書き込みが済んでから帳簿に足す。逆順だと、保存に失敗した仕訳が画面にだけ残る。
fn commit(app: &mut crate::App, entry: Entry) -> Response {
    if let Err(e) = app.store.append(&Event::EntryPosted(entry.clone())) {
        return error(500, &format!("保存に失敗しました: {e}"));
    }
    let value = entry_json(&app.book, &entry);
    app.book.add_entry(entry);
    ok(201, value)
}

fn summary(state: &State, request: &Request, _: &Params) -> Response {
    let requested = match month_query(request) {
        Ok(month) => month,
        Err(response) => return response,
    };
    let app = state.app.lock().unwrap();
    let months = app.book.months();
    let month = match requested {
        Some(month) => month,
        None => months.first().cloned().unwrap_or_default(),
    };

    let monthly = app.book.balances(Some(&month));
    let overall = app.book.balances(None);
    let mut income: i64 = 0;
    let mut expense: i64 = 0;
    let mut incomes = Vec::new();
    let mut expenses = Vec::new();
    let mut assets = Vec::new();
    let mut net_worth: i64 = 0;
    for (account, (this_month, all_time)) in app
        .book
        .accounts()
        .iter()
        .zip(monthly.iter().zip(overall.iter()))
    {
        let amount = this_month.amount(account.kind);
        let row = object(
            vec![("id", account.id.into()), ("name", account.name.as_str().into()), ("amount", amount.into())],
        );
        match account.kind {
            Kind::Income if amount != 0 => {
                income = income.saturating_add(amount);
                incomes.push(row);
            }
            Kind::Expense if amount != 0 => {
                expense = expense.saturating_add(amount);
                expenses.push(row);
            }
            _ => {}
        }
        let balance = all_time.amount(account.kind);
        match account.kind {
            Kind::Asset => {
                net_worth = net_worth.saturating_add(balance);
                assets.push(account_json(account, balance));
            }
            Kind::Liability => {
                net_worth = net_worth.saturating_sub(balance);
                assets.push(account_json(account, balance));
            }
            _ => {}
        }
    }
    let mut month_values = Vec::new();
    for item in &months {
        month_values.push(Value::from(item.as_str()));
    }
    ok(
        200,
        object(vec![
            ("month", month.into()),
            ("months", Value::Array(month_values)),
            ("income", income.into()),
            ("expense", expense.into()),
            ("net", income.saturating_sub(expense).into()),
            ("incomes", Value::Array(incomes)),
            ("expenses", Value::Array(expenses)),
            ("accounts", Value::Array(assets)),
            ("net_worth", net_worth.into()),
        ]),
    )
}

fn trial_balance(state: &State, _: &Request, _: &Params) -> Response {
    let app = state.app.lock().unwrap();
    let mut rows = Vec::new();
    let mut debit: u64 = 0;
    let mut credit: u64 = 0;
    for (account, balance) in app
        .book
        .accounts()
        .iter()
        .zip(app.book.balances(None).iter())
    {
        debit = debit.saturating_add(balance.debit);
        credit = credit.saturating_add(balance.credit);
        rows.push(object(vec![
            ("id", account.id.into()),
            ("name", account.name.as_str().into()),
            ("kind", account.kind.code().into()),
            ("kind_label", kind_label(account.kind).into()),
            ("debit", to_i64(balance.debit).into()),
            ("credit", to_i64(balance.credit).into()),
            ("balance", balance.amount(account.kind).into()),
        ]));
    }
    ok(
        200,
        object(vec![
            ("rows", Value::Array(rows)),
            ("debit", to_i64(debit).into()),
            ("credit", to_i64(credit).into()),
            ("balanced", (debit == credit).into()),
        ]),
    )
}
