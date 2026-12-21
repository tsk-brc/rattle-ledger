use crate::{Request, Response};

pub type Params = Vec<(String, String)>;

/// クロージャではなく関数ポインタにしているのは、状態を共有する手段を`S`に一本化するため。
pub type Handler<S> = fn(&S, &Request, &Params) -> Response;

enum Segment {
    Fixed(String),
    Param(String),
}

struct Route<S> {
    method: &'static str,
    segments: Vec<Segment>,
    handler: Handler<S>,
}

pub struct Router<S> {
    routes: Vec<Route<S>>,
    fallback: Option<Handler<S>>,
}

enum Found<S> {
    Route(Handler<S>, Params),
    OtherMethod,
    Nothing,
}

impl<S> Router<S> {
    pub fn new() -> Router<S> {
        Router {
            routes: Vec::new(),
            fallback: None,
        }
    }

    pub fn add(&mut self, method: &'static str, pattern: &str, handler: Handler<S>) {
        let mut segments = Vec::new();
        for part in pattern.split('/') {
            if part.is_empty() {
                continue;
            }
            match part.strip_prefix(':') {
                Some(name) => segments.push(Segment::Param(name.to_string())),
                None => segments.push(Segment::Fixed(part.to_string())),
            }
        }
        self.routes.push(Route {
            method,
            segments,
            handler,
        });
    }

    pub fn get(&mut self, pattern: &str, handler: Handler<S>) {
        self.add("GET", pattern, handler);
    }

    pub fn post(&mut self, pattern: &str, handler: Handler<S>) {
        self.add("POST", pattern, handler);
    }

    /// どのルートにも当たらなかったGETだけを受け持つ。
    pub fn fallback(&mut self, handler: Handler<S>) {
        self.fallback = Some(handler);
    }

    fn find(&self, method: &str, path: &str) -> Found<S> {
        let mut parts = Vec::new();
        for part in path.split('/') {
            if !part.is_empty() {
                parts.push(part);
            }
        }
        let mut other_method = false;
        for route in &self.routes {
            if route.segments.len() != parts.len() {
                continue;
            }
            let mut params = Vec::new();
            let mut matched = true;
            for (segment, part) in route.segments.iter().zip(parts.iter()) {
                match segment {
                    Segment::Fixed(text) => {
                        if text != part {
                            matched = false;
                            break;
                        }
                    }
                    Segment::Param(name) => params.push((name.clone(), part.to_string())),
                }
            }
            if !matched {
                continue;
            }
            if route.method == method {
                return Found::Route(route.handler, params);
            }
            other_method = true;
        }
        if other_method {
            Found::OtherMethod
        } else {
            Found::Nothing
        }
    }

    pub fn dispatch(&self, state: &S, request: &Request) -> Response {
        match self.find(&request.method, &request.path) {
            Found::Route(handler, params) => handler(state, request, &params),
            Found::OtherMethod => error(405, "このメソッドは使えない"),
            Found::Nothing => {
                if request.method == "GET" {
                    if let Some(handler) = self.fallback {
                        return handler(state, request, &Vec::new());
                    }
                }
                error(404, "見つからない")
            }
        }
    }
}

pub fn param<'a>(params: &'a Params, name: &str) -> Option<&'a str> {
    for (key, value) in params {
        if key == name {
            return Some(value.as_str());
        }
    }
    None
}

fn error(status: u16, message: &str) -> Response {
    Response::text(status, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(_: &u8, _: &Request, params: &Params) -> Response {
        Response::text(200, param(params, "id").unwrap_or("none"))
    }

    fn request(method: &str, path: &str) -> Request {
        Request {
            method: method.to_string(),
            path: path.to_string(),
            query: Vec::new(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    #[test]
    fn matches_routes() {
        let mut router: Router<u8> = Router::new();
        router.get("/items/:id", hello);
        assert_eq!(router.dispatch(&0, &request("GET", "/items/7")).body, b"7".to_vec());
        assert_eq!(router.dispatch(&0, &request("POST", "/items/7")).status, 405);
        assert_eq!(router.dispatch(&0, &request("GET", "/other")).status, 404);
    }
}
