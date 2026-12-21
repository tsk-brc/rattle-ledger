mod api;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use http::{Config, Params, Request, Response, Router};
use ledger::{Book, Kind};
use store::{Event, Store};

pub struct App {
    pub book: Book,
    pub store: Store,
}

pub struct State {
    /// 帳簿とログは必ず一緒に更新するので、1つのロックで守る。
    pub app: Mutex<App>,
    pub web: PathBuf,
}

fn setting(name: &str, default: &str) -> String {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => value,
        _ => default.to_string(),
    }
}

/// 初回起動で空の帳簿だと何も入力できないので、よく使う科目を用意する。
const STARTER_ACCOUNTS: [(&str, Kind); 16] = [
    ("現金", Kind::Asset),
    ("普通預金", Kind::Asset),
    ("電子マネー", Kind::Asset),
    ("クレジットカード", Kind::Liability),
    ("開始残高", Kind::Equity),
    ("給与", Kind::Income),
    ("その他収入", Kind::Income),
    ("食費", Kind::Expense),
    ("日用品", Kind::Expense),
    ("住居費", Kind::Expense),
    ("水道光熱費", Kind::Expense),
    ("通信費", Kind::Expense),
    ("交通費", Kind::Expense),
    ("娯楽費", Kind::Expense),
    ("医療費", Kind::Expense),
    ("その他支出", Kind::Expense),
];

fn seed(app: &mut App) -> Result<(), String> {
    for (name, kind) in STARTER_ACCOUNTS {
        let account = app
            .book
            .draft_account(name, kind)
            .map_err(|e| e.to_string())?;
        app.store
            .append(&Event::AccountOpened(account.clone()))
            .map_err(|e| e.to_string())?;
        app.book.add_account(account);
    }
    Ok(())
}

fn static_files(state: &State, request: &Request, _: &Params) -> Response {
    match http::serve_file(&state.web, &request.path) {
        Some(response) => response,
        None => Response::text(404, "見つからない"),
    }
}

fn run() -> Result<(), String> {
    let port = setting("PORT", "8080");
    let data = setting("DATA_DIR", "/data");
    let web = setting("WEB_DIR", "/app/web");

    let (store, events) = Store::open(Path::new(&data))?;
    let count = events.len();
    let book = store::replay(events)?;
    println!("{}から{}件のイベントを読んだ", store.path().display(), count);
    let mut app = App { book, store };
    if app.book.accounts().is_empty() {
        seed(&mut app)?;
    }

    let mut router = Router::new();
    api::routes(&mut router);
    router.fallback(static_files);

    let state = State {
        app: Mutex::new(app),
        web: PathBuf::from(web),
    };
    // コンテナの外からのポート転送を受けるため、全インターフェースで待ち受ける。
    http::serve(Config::new(&format!("0.0.0.0:{port}")), router, state).map_err(|e| e.to_string())
}

fn main() {
    if let Err(error) = run() {
        println!("error: {error}");
        std::process::exit(1);
    }
}
