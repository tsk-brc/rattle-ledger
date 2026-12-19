//! keep-aliveには対応せず、1つの接続で1つのリクエストだけを処理して閉じる。

mod files;
mod request;
mod response;
mod router;
mod server;

pub use files::serve_file;
pub use request::{percent_decode, read_request, Request, RequestError};
pub use response::Response;
pub use router::{param, Handler, Params, Router};
pub use server::{serve, Config};
