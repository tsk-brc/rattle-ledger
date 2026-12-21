use std::io::{self, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use crate::{read_request, RequestError, Response, Router};

pub struct Config {
    pub address: String,
    /// 接続ごとにスレッドを立てるので、上限を超えた分は503で断ってメモリを守る。
    pub max_connections: usize,
    /// 送り終えない遅いクライアントにスレッドを握られ続けないための時間。
    pub timeout: Duration,
}

impl Config {
    pub fn new(address: &str) -> Config {
        Config {
            address: address.to_string(),
            max_connections: 64,
            timeout: Duration::from_secs(10),
        }
    }
}

struct Shared<S> {
    router: Router<S>,
    state: S,
    active: AtomicUsize,
    config: Config,
}

pub fn serve<S: Send + Sync + 'static>(
    config: Config,
    router: Router<S>,
    state: S,
) -> io::Result<()> {
    let listener = TcpListener::bind(config.address.as_str())?;
    println!("listening on http://{}", config.address);
    let shared = Arc::new(Shared {
        router,
        state,
        active: AtomicUsize::new(0),
        config,
    });

    for stream in listener.incoming() {
        let mut stream = match stream {
            Ok(stream) => stream,
            Err(error) => {
                println!("accept failed: {error}");
                continue;
            }
        };
        let busy = shared.active.fetch_add(1, Ordering::AcqRel) >= shared.config.max_connections;
        if busy {
            shared.active.fetch_sub(1, Ordering::AcqRel);
            let _ = stream.set_write_timeout(Some(shared.config.timeout));
            let _ = Response::text(503, "混み合っている").write_to(&mut stream);
            continue;
        }
        let shared = shared.clone();
        thread::spawn(move || {
            handle(&shared, stream);
            shared.active.fetch_sub(1, Ordering::AcqRel);
        });
    }
    Ok(())
}

fn handle<S>(shared: &Shared<S>, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(shared.config.timeout));
    let _ = stream.set_write_timeout(Some(shared.config.timeout));
    let response = match read_request(&mut stream) {
        Ok(request) => {
            let response = shared.router.dispatch(&shared.state, &request);
            println!("{} {} {}", request.method, request.path, response.status);
            response
        }
        Err(RequestError::Closed) | Err(RequestError::Io) => return,
        Err(RequestError::TooLarge) => Response::text(413, "リクエストが大きすぎる"),
        Err(RequestError::Malformed(reason)) => Response::text(400, reason),
    };
    let _ = response.write_to(&mut stream);
    let _ = stream.flush();
}
