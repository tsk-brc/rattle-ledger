use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use json::{object, Value};
use ledger::{Account, Book, Date, Entry, Kind, Line};

pub enum Event {
    AccountOpened(Account),
    EntryPosted(Entry),
}

pub struct Store {
    path: PathBuf,
    file: File,
}

impl Store {
    pub fn open(dir: &Path) -> Result<(Store, Vec<Event>), String> {
        fs::create_dir_all(dir).map_err(|e| format!("{}を作れない: {e}", dir.display()))?;
        let path = dir.join("ledger.jsonl");
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(format!("{}を読めない: {error}", path.display())),
        };

        // 書き込み中に落ちると最後の行が途中で切れる。その行は応答を返す前の変更なので、捨てて続ける。
        let complete = match text.rfind('\n') {
            Some(end) => end + 1,
            None => 0,
        };
        if complete < text.len() {
            println!("warning: {}の末尾の書きかけの行を捨てる", path.display());
            let file = OpenOptions::new()
                .write(true)
                .open(&path)
                .map_err(|e| e.to_string())?;
            file.set_len(complete as u64).map_err(|e| e.to_string())?;
        }

        let mut events = Vec::new();
        for (index, line) in text[..complete].lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            match decode(line) {
                Ok(event) => events.push(event),
                Err(error) => return Err(format!("{}の{}行目: {error}", path.display(), index + 1)),
            }
        }

        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| format!("{}を開けない: {e}", path.display()))?;
        Ok((Store { path, file }, events))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// ディスクに届いてから返す。返った後に応答するので、成功と答えた変更は電源断でも残る。
    pub fn append(&mut self, event: &Event) -> io::Result<()> {
        let mut line = encode(event);
        line.push('\n');
        self.file.write_all(line.as_bytes())?;
        self.file.sync_data()
    }
}

/// イベントを順に帳簿へ当てる。検証は新規の変更と同じ関数で行い、ログが手で壊されていても帳簿の決まりは崩さない。
pub fn replay(events: Vec<Event>) -> Result<Book, String> {
    let mut book = Book::new();
    for event in events {
        match event {
            Event::AccountOpened(account) => {
                let drafted = book
                    .draft_account(&account.name, account.kind)
                    .map_err(|e| e.to_string())?;
                if drafted.id != account.id {
                    return Err(format!("科目のidが連番でない: {}", account.id));
                }
                book.add_account(drafted);
            }
            Event::EntryPosted(entry) => {
                let drafted = match entry.reverses {
                    Some(original) => book.draft_reversal(original, entry.date),
                    None => book.draft_entry(entry.date, &entry.memo, entry.lines.clone()),
                }
                .map_err(|e| format!("仕訳{}: {e}", entry.id))?;
                if drafted.id != entry.id || drafted.lines != entry.lines {
                    return Err(format!("仕訳{}が記録と一致しない", entry.id));
                }
                book.add_entry(drafted);
            }
        }
    }
    Ok(book)
}

// キー名と"type"の値を変えると、保存済みのログが読めなくなる。

pub fn encode(event: &Event) -> String {
    let value = match event {
        Event::AccountOpened(account) => object(vec![
            ("type", "account_opened".into()),
            ("id", account.id.into()),
            ("name", account.name.as_str().into()),
            ("kind", account.kind.code().into()),
        ]),
        Event::EntryPosted(entry) => object(vec![
            ("type", "entry_posted".into()),
            ("id", entry.id.into()),
            ("date", entry.date.to_string().into()),
            ("memo", entry.memo.as_str().into()),
            ("lines", Value::Array(entry.lines.iter().map(encode_line).collect())),
            ("reverses", match entry.reverses {
                Some(id) => id.into(),
                None => Value::Null,
            }),
        ]),
    };
    value.to_json()
}

fn encode_line(line: &Line) -> Value {
    object(vec![
        ("account", line.account.into()),
        ("debit", (line.debit as i64).into()),
        ("credit", (line.credit as i64).into()),
    ])
}

pub fn decode(text: &str) -> Result<Event, String> {
    let value = json::parse(text).map_err(|e| e.to_string())?;
    match field_str(&value, "type")? {
        "account_opened" => {
            let kind = field_str(&value, "kind")?;
            Ok(Event::AccountOpened(Account {
                id: field_u32(&value, "id")?,
                name: field_str(&value, "name")?.to_string(),
                kind: Kind::parse(kind).ok_or_else(|| format!("不明な科目の種類: {kind}"))?,
            }))
        }
        "entry_posted" => {
            let date = field_str(&value, "date")?;
            let mut lines = Vec::new();
            for item in value
                .get("lines")
                .and_then(Value::as_array)
                .ok_or_else(|| "linesが無い".to_string())?
            {
                lines.push(Line {
                    account: field_u32(item, "account")?,
                    debit: field_u64(item, "debit")?,
                    credit: field_u64(item, "credit")?,
                });
            }
            let reverses = match value.get("reverses") {
                None => None,
                Some(item) if item.is_null() => None,
                Some(_) => Some(field_u32(&value, "reverses")?),
            };
            Ok(Event::EntryPosted(Entry {
                id: field_u32(&value, "id")?,
                date: Date::parse(date).ok_or_else(|| format!("日付が正しくない: {date}"))?,
                memo: field_str(&value, "memo")?.to_string(),
                lines,
                reverses,
            }))
        }
        other => Err(format!("不明なイベント: {other}")),
    }
}

fn field_str<'a>(value: &'a Value, name: &str) -> Result<&'a str, String> {
    value
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{name}が文字列でない"))
}

fn field_u64(value: &Value, name: &str) -> Result<u64, String> {
    match value.get(name).and_then(Value::as_i64) {
        Some(number) if number >= 0 => Ok(number as u64),
        _ => Err(format!("{name}が0以上の整数でない")),
    }
}

fn field_u32(value: &Value, name: &str) -> Result<u32, String> {
    let number = field_u64(value, name)?;
    if number > u32::MAX as u64 {
        return Err(format!("{name}が大きすぎる"));
    }
    Ok(number as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_events() {
        let entry = Entry {
            id: 3,
            date: Date::parse("2026-12-19").unwrap(),
            memo: "取消: #2 \"昼\"".to_string(),
            lines: vec![
                Line { account: 2, debit: 0, credit: 980 },
                Line { account: 1, debit: 980, credit: 0 },
            ],
            reverses: Some(2),
        };
        match decode(&encode(&Event::EntryPosted(entry.clone()))).unwrap() {
            Event::EntryPosted(decoded) => assert_eq!(decoded, entry),
            Event::AccountOpened(_) => panic!("wrong event"),
        }
    }

    #[test]
    fn replay_refuses_unbalanced_logs() {
        let events = vec![
            decode(r#"{"type":"account_opened","id":1,"name":"現金","kind":"asset"}"#).unwrap(),
            decode(r#"{"type":"account_opened","id":2,"name":"食費","kind":"expense"}"#).unwrap(),
            decode(r#"{"type":"entry_posted","id":1,"date":"2026-12-01","memo":"","lines":[{"account":2,"debit":5,"credit":0},{"account":1,"debit":0,"credit":4}],"reverses":null}"#).unwrap(),
        ];
        assert!(replay(events).is_err());
    }
}
