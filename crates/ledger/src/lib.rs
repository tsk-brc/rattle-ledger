//! 入出力を持たせない。保存や通信の都合を持ち込まず、帳簿の決まりだけをここで守る。
//!
//! 帳簿は追記だけで、仕訳を消したり書き換えたりはしない。取り消しは逆仕訳を足して表す。

mod book;
mod date;

pub use book::{Account, Balance, Book, Entry, Kind, LedgerError, Line, MAX_AMOUNT, MAX_LINES};
pub use date::Date;
