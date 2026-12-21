use std::fmt;
use crate::Date;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Asset,
    Liability,
    Equity,
    Income,
    Expense,
}

impl Kind {
    pub fn all() -> [Kind; 5] {
        [
            Kind::Asset,
            Kind::Liability,
            Kind::Equity,
            Kind::Income,
            Kind::Expense,
        ]
    }

    /// 保存形式とAPIで使う名前。変えると保存済みのイベントログが読めなくなる。
    pub fn code(self) -> &'static str {
        match self {
            Kind::Asset => "asset",
            Kind::Liability => "liability",
            Kind::Equity => "equity",
            Kind::Income => "income",
            Kind::Expense => "expense",
        }
    }

    pub fn parse(code: &str) -> Option<Kind> {
        for kind in Kind::all() {
            if kind.code() == code {
                return Some(kind);
            }
        }
        None
    }

    pub fn debit_normal(self) -> bool {
        matches!(self, Kind::Asset | Kind::Expense)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub id: u32,
    pub name: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub account: u32,
    pub debit: u64,
    pub credit: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: u32,
    pub date: Date,
    pub memo: String,
    pub lines: Vec<Line>,
    /// 逆仕訳なら、取り消した仕訳のid。
    pub reverses: Option<u32>,
}

impl Entry {
    pub fn total(&self) -> u64 {
        let mut total = 0;
        for line in &self.lines {
            total += line.debit;
        }
        total
    }
}

/// 1行の金額の上限(1兆円)。MAX_LINES行の合計でもu64に収まるので、1つの仕訳の中では桁あふれしない。
pub const MAX_AMOUNT: u64 = 1_000_000_000_000;
pub const MAX_LINES: usize = 100;
const MAX_ACCOUNTS: usize = 500;
const MAX_NAME_CHARS: usize = 40;
const MAX_MEMO_CHARS: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub enum LedgerError {
    EmptyName,
    NameTooLong,
    DuplicateName(String),
    TooManyAccounts,
    UnknownAccount(u32),
    TooFewLines,
    TooManyLines,
    /// 何行目か(1から数える)。
    NoAmount(usize),
    BothSides(usize),
    AmountTooLarge(usize),
    Unbalanced { debit: u64, credit: u64 },
    MemoTooLong,
    UnknownEntry(u32),
    AlreadyReversed(u32),
    ReversingReversal(u32),
}

impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LedgerError::EmptyName => write!(f, "科目名を入力してください"),
            LedgerError::NameTooLong => write!(f, "科目名は{MAX_NAME_CHARS}文字までです"),
            LedgerError::DuplicateName(name) => write!(f, "「{name}」という科目はすでにあります"),
            LedgerError::TooManyAccounts => write!(f, "科目は{MAX_ACCOUNTS}個までです"),
            LedgerError::UnknownAccount(id) => write!(f, "科目{id}は存在しません"),
            LedgerError::TooFewLines => write!(f, "仕訳には2行以上が必要です"),
            LedgerError::TooManyLines => write!(f, "仕訳は{MAX_LINES}行までです"),
            LedgerError::NoAmount(row) => write!(f, "{row}行目に金額がありません"),
            LedgerError::BothSides(row) => write!(f, "{row}行目は借方と貸方の片方だけに金額を入れてください"),
            LedgerError::AmountTooLarge(row) => write!(f, "{row}行目の金額が大きすぎます"),
            LedgerError::Unbalanced { debit, credit } => {
                write!(f, "借方の合計({debit})と貸方の合計({credit})が一致しません")
            }
            LedgerError::MemoTooLong => write!(f, "摘要は{MAX_MEMO_CHARS}文字までです"),
            LedgerError::UnknownEntry(id) => write!(f, "仕訳{id}は存在しません"),
            LedgerError::AlreadyReversed(id) => write!(f, "仕訳{id}はすでに取り消されています"),
            LedgerError::ReversingReversal(id) => write!(f, "仕訳{id}は取り消しの仕訳なので、取り消せません"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Balance {
    pub account: u32,
    pub debit: u64,
    pub credit: u64,
}

impl Balance {
    /// 科目が増える側を正とした残高。
    pub fn amount(&self, kind: Kind) -> i64 {
        let (plus, minus) = if kind.debit_normal() {
            (self.debit, self.credit)
        } else {
            (self.credit, self.debit)
        };
        let cap = i64::MAX as u64;
        if plus >= minus {
            (plus - minus).min(cap) as i64
        } else {
            -((minus - plus).min(cap) as i64)
        }
    }
}

pub struct Book {
    accounts: Vec<Account>,
    entries: Vec<Entry>,
}

impl Book {
    pub fn new() -> Book {
        Book {
            accounts: Vec::new(),
            entries: Vec::new(),
        }
    }

    pub fn accounts(&self) -> &Vec<Account> {
        &self.accounts
    }

    pub fn entries(&self) -> &Vec<Entry> {
        &self.entries
    }

    /// idは1からの連番で、消さないので位置と一致する。
    pub fn account(&self, id: u32) -> Option<&Account> {
        if id == 0 {
            return None;
        }
        self.accounts.get((id - 1) as usize)
    }

    pub fn entry(&self, id: u32) -> Option<&Entry> {
        if id == 0 {
            return None;
        }
        self.entries.get((id - 1) as usize)
    }

    /// 検証して、次に足す科目を作る。帳簿は変えないので、保存に失敗しても帳簿と保存先がずれない。
    pub fn draft_account(&self, name: &str, kind: Kind) -> Result<Account, LedgerError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(LedgerError::EmptyName);
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(LedgerError::NameTooLong);
        }
        if self.accounts.len() >= MAX_ACCOUNTS {
            return Err(LedgerError::TooManyAccounts);
        }
        for account in &self.accounts {
            if account.name == name {
                return Err(LedgerError::DuplicateName(name.to_string()));
            }
        }
        Ok(Account {
            id: self.accounts.len() as u32 + 1,
            name: name.to_string(),
            kind,
        })
    }

    /// `draft_account`が返したものだけを渡す。
    pub fn add_account(&mut self, account: Account) {
        self.accounts.push(account);
    }

    pub fn draft_entry(
        &self,
        date: Date,
        memo: &str,
        lines: Vec<Line>,
    ) -> Result<Entry, LedgerError> {
        self.draft(date, memo, lines, None)
    }

    pub fn draft_reversal(&self, id: u32, date: Date) -> Result<Entry, LedgerError> {
        let original = match self.entry(id) {
            Some(entry) => entry,
            None => return Err(LedgerError::UnknownEntry(id)),
        };
        if original.reverses.is_some() {
            return Err(LedgerError::ReversingReversal(id));
        }
        if self.reversal_of(id).is_some() {
            return Err(LedgerError::AlreadyReversed(id));
        }
        let mut lines = Vec::new();
        for line in &original.lines {
            lines.push(Line {
                account: line.account,
                debit: line.credit,
                credit: line.debit,
            });
        }
        let memo = format!("取消: #{} {}", id, original.memo);
        let memo: String = memo.chars().take(MAX_MEMO_CHARS).collect();
        self.draft(date, &memo, lines, Some(id))
    }

    pub fn reversal_of(&self, id: u32) -> Option<u32> {
        for entry in &self.entries {
            if entry.reverses == Some(id) {
                return Some(entry.id);
            }
        }
        None
    }

    fn draft(
        &self,
        date: Date,
        memo: &str,
        lines: Vec<Line>,
        reverses: Option<u32>,
    ) -> Result<Entry, LedgerError> {
        let memo = memo.trim();
        if memo.chars().count() > MAX_MEMO_CHARS {
            return Err(LedgerError::MemoTooLong);
        }
        if lines.len() < 2 {
            return Err(LedgerError::TooFewLines);
        }
        if lines.len() > MAX_LINES {
            return Err(LedgerError::TooManyLines);
        }
        let mut debit: u64 = 0;
        let mut credit: u64 = 0;
        for (index, line) in lines.iter().enumerate() {
            let row = index + 1;
            if self.account(line.account).is_none() {
                return Err(LedgerError::UnknownAccount(line.account));
            }
            if line.debit == 0 && line.credit == 0 {
                return Err(LedgerError::NoAmount(row));
            }
            if line.debit != 0 && line.credit != 0 {
                return Err(LedgerError::BothSides(row));
            }
            if line.debit > MAX_AMOUNT || line.credit > MAX_AMOUNT {
                return Err(LedgerError::AmountTooLarge(row));
            }
            debit += line.debit;
            credit += line.credit;
        }
        if debit != credit {
            return Err(LedgerError::Unbalanced { debit, credit });
        }
        Ok(Entry {
            id: self.entries.len() as u32 + 1,
            date,
            memo: memo.to_string(),
            lines,
            reverses,
        })
    }

    /// `draft_entry`か`draft_reversal`が返したものだけを渡す。
    pub fn add_entry(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    pub fn balances(&self, month: Option<&str>) -> Vec<Balance> {
        let mut balances = Vec::new();
        for account in &self.accounts {
            balances.push(Balance {
                account: account.id,
                debit: 0,
                credit: 0,
            });
        }
        for entry in &self.entries {
            if let Some(month) = month {
                if entry.date.month_key() != month {
                    continue;
                }
            }
            for line in &entry.lines {
                let index = match line.account.checked_sub(1) {
                    Some(index) => index as usize,
                    None => continue,
                };
                if let Some(balance) = balances.get_mut(index) {
                    // 何年分も積み上げた合計は理論上あふれうるので、止めて表示が壊れないようにする。
                    balance.debit = balance.debit.saturating_add(line.debit);
                    balance.credit = balance.credit.saturating_add(line.credit);
                }
            }
        }
        balances
    }

    pub fn months(&self) -> Vec<String> {
        let mut months: Vec<String> = Vec::new();
        for entry in &self.entries {
            let key = entry.date.month_key();
            if !months.contains(&key) {
                months.push(key);
            }
        }
        months.sort();
        months.reverse();
        months
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date() -> Date {
        Date::parse("2026-12-01").unwrap()
    }

    fn book() -> Book {
        let mut book = Book::new();
        for (name, kind) in [
            ("現金", Kind::Asset),
            ("食費", Kind::Expense),
            ("給与", Kind::Income),
        ] {
            let account = book.draft_account(name, kind).unwrap();
            book.add_account(account);
        }
        book
    }

    fn pair(debit_account: u32, credit_account: u32, amount: u64) -> Vec<Line> {
        vec![
            Line { account: debit_account, debit: amount, credit: 0 },
            Line { account: credit_account, debit: 0, credit: amount },
        ]
    }

    #[test]
    fn posts_and_balances() {
        let mut book = book();
        let salary = book.draft_entry(date(), "給与", pair(1, 3, 300_000)).unwrap();
        book.add_entry(salary);
        let lunch = book.draft_entry(date(), "昼食", pair(2, 1, 1_200)).unwrap();
        book.add_entry(lunch);

        let balances = book.balances(None);
        assert_eq!(balances[0].amount(Kind::Asset), 298_800);
        assert_eq!(balances[1].amount(Kind::Expense), 1_200);
        assert_eq!(balances[2].amount(Kind::Income), 300_000);
        assert_eq!(book.balances(Some("2026-11"))[0].debit, 0);
        assert_eq!(book.months(), vec!["2026-12".to_string()]);
    }

    #[test]
    fn refuses_bad_entries() {
        let book = book();
        let unbalanced =
            vec![Line { account: 1, debit: 10, credit: 0 }, Line { account: 2, debit: 0, credit: 9 }];
        assert_eq!(book.draft_entry(date(), "", unbalanced), Err(LedgerError::Unbalanced { debit: 10, credit: 9 }));
        assert_eq!(book.draft_entry(date(), "", pair(1, 9, 10)), Err(LedgerError::UnknownAccount(9)));
        assert_eq!(book.draft_entry(date(), "", pair(1, 2, 0)), Err(LedgerError::NoAmount(1)));
        let huge = pair(1, 2, MAX_AMOUNT + 1);
        assert_eq!(book.draft_entry(date(), "", huge), Err(LedgerError::AmountTooLarge(1)));
        assert_eq!(book.draft_account("現金", Kind::Asset), Err(LedgerError::DuplicateName("現金".to_string())));
    }

    #[test]
    fn reverses_once() {
        let mut book = book();
        let lunch = book.draft_entry(date(), "昼食", pair(2, 1, 1_200)).unwrap();
        book.add_entry(lunch);
        let reversal = book.draft_reversal(1, date()).unwrap();
        assert_eq!(reversal.lines[0], Line { account: 2, debit: 0, credit: 1_200 });
        book.add_entry(reversal);
        assert_eq!(book.balances(None)[1].amount(Kind::Expense), 0);
        assert_eq!(book.draft_reversal(1, date()), Err(LedgerError::AlreadyReversed(1)));
        assert_eq!(book.draft_reversal(2, date()), Err(LedgerError::ReversingReversal(2)));
    }
}
