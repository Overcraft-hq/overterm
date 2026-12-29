//! The made-up server where a connection finds it.

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::api::Api;
use crate::lists::{Answer, Lists, Watch, refusal};

/// Ends with all its connections when it is dropped.
pub struct Fake {
    address: SocketAddr,
    shared: Arc<Shared>,
}

/// A request, as it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub method: String,
    pub path: String,
    /// By their names in small letters.
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

/// An answer said word for word.
#[derive(Clone, Debug)]
pub struct Reply {
    pub code: u16,
    pub content_type: &'static str,
    pub retry_after: Option<&'static str>,
    pub body: Vec<u8>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

/// Makes an answer to a path, with all that is asked behind its `?`.
type Makes = Arc<dyn Fn(&str) -> Reply + Send + Sync>;

/// What a log that is followed says next, by how often it did before.
type Tells = Arc<dyn Fn(usize) -> Vec<u8> + Send + Sync>;

/// What a request that isn't a GET comes to: an answer, or none and the end of its connection.
type Takes = Arc<dyn Fn(&Asked) -> Option<Reply> + Send + Sync>;

#[derive(Default)]
struct State {
    api: Option<Api>,
    lists: BTreeMap<String, Lists>,
    says: Vec<(String, Reply)>,
    makes: Vec<(String, Makes)>,
    takes: Vec<(String, String, Takes)>,
    tells: Vec<(String, Duration, Tells)>,
    asked: Vec<Asked>,
    is_holding: bool,
    /// How often all connections were cut.
    cuts: u64,
    /// How often all watches were ended.
    ends: u64,
    watches: usize,
    is_over: bool,
}

impl Reply {
    /// JSON, as the server's own answers are.
    pub fn json(code: u16, body: impl Into<Vec<u8>>) -> Self {
        Self { code, content_type: "application/json", retry_after: None, body: body.into() }
    }

    /// Plain words, as `kubectl proxy` says that it has no answer.
    pub fn words(code: u16, body: &str) -> Self {
        Self { content_type: "text/plain; charset=utf-8", ..Self::json(code, body) }
    }
}

impl Fake {
    /// Serves nothing yet: every path is a 404.
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port on 127.0.0.1");
        let address = listener.local_addr().expect("its own address");
        let shared = Arc::<Shared>::default();
        let theirs = shared.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if theirs.lock().is_over {
                    return;
                }
                let shared = theirs.clone();
                // Whoever asked may be gone: then nobody is to be told.
                std::thread::spawn(move || shared.serve(stream).ok());
            }
        });
        Self { address, shared }
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Serves these kinds.
    pub fn serves(&self, api: Api) {
        self.shared.change(|state| state.api = Some(api));
    }

    /// Changes the objects at `path`, a kind's without a namespace in it:
    /// `/apis/apps/v1/deployments`. Watches of them hear of it.
    pub fn list(&self, path: &str, change: impl FnOnce(&mut Lists)) {
        self.shared.change(|state| {
            change(state.lists.entry(path.to_owned()).or_insert_with(Lists::new));
        });
    }

    /// Answers so from now on to a GET of every path that begins with `path`, the last one
    /// said first; `None` takes it back.
    pub fn says(&self, path: &str, reply: Option<Reply>) {
        self.shared.change(|state| {
            state.says.retain(|(said, _)| said != path);
            state.says.extend(reply.map(|reply| (path.to_owned(), reply)));
        });
    }

    /// Makes the answer to a GET of every path that begins with `path` and that nothing else was
    /// [said](Self::says) of.
    pub fn makes(&self, path: &str, makes: impl Fn(&str) -> Reply + Send + Sync + 'static) {
        self.shared.change(|state| state.makes.push((path.to_owned(), Arc::new(makes))));
    }

    /// Goes on with every log at a path that begins with `path` and is followed: `tells` says
    /// what comes next, a time `every`.
    pub fn tells(
        &self,
        path: &str,
        every: Duration,
        tells: impl Fn(usize) -> Vec<u8> + Send + Sync + 'static,
    ) {
        self.shared.change(|state| state.tells.push((path.to_owned(), every, Arc::new(tells))));
    }

    /// Takes every `method` that isn't GET at just this `path`, whatever is asked behind its
    /// `?`; the last one that was said counts. What isn't taken so is a 405. It may wait for as
    /// long as it likes, and nobody else waits for it.
    pub fn takes(
        &self,
        method: &str,
        path: &str,
        takes: impl Fn(&Asked) -> Option<Reply> + Send + Sync + 'static,
    ) {
        self.shared.change(|state| {
            state.takes.push((method.to_owned(), path.to_owned(), Arc::new(takes)));
        });
    }

    /// Takes requests, and answers none before this is over.
    pub fn holds(&self, is_holding: bool) {
        self.shared.change(|state| state.is_holding = is_holding);
    }

    /// Closes every connection there is, in the middle of a word or not.
    pub fn cuts(&self) {
        self.shared.change(|state| state.cuts += 1);
    }

    /// Ends every watch, as a server does when its time is over.
    pub fn ends(&self) {
        self.shared.change(|state| state.ends += 1);
    }

    /// All there was, in the order it came.
    pub fn requests(&self) -> Vec<Asked> {
        self.shared.lock().asked.clone()
    }

    /// The same, as `GET /version`.
    pub fn asked(&self) -> Vec<String> {
        let requests = self.requests();
        requests.into_iter().map(|it| format!("{} {}", it.method, it.path)).collect()
    }

    /// How many watches are open.
    pub fn watches(&self) -> usize {
        self.shared.lock().watches
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.shared.change(|state| state.is_over = true);
        // It waits for a connection, and then sees that it is over.
        let _ = TcpStream::connect(self.address);
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.lock());
        self.changed.notify_all();
    }

    /// As many requests as come over one connection.
    fn serve(&self, stream: TcpStream) -> io::Result<()> {
        let mut reader = BufReader::new(stream);
        while let Some(asked) = read(&mut reader)? {
            let mut state = self.lock();
            state.asked.push(asked.clone());
            let cuts = state.cuts;
            let is_cut = |state: &State| state.is_over || state.cuts != cuts;
            while state.is_holding && !is_cut(&state) {
                state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
            }
            if is_cut(&state) {
                return Ok(());
            }
            let came = match state.takes(&asked) {
                Some(takes) => {
                    drop(state);
                    let Some(reply) = takes(&asked) else { return Ok(()) };
                    Came::Reply(reply)
                }
                None => {
                    let came = state.answer(&asked);
                    drop(state);
                    came
                }
            };
            let stream = reader.get_mut();
            match came {
                Came::Reply(reply) => write(stream, &reply)?,
                Came::Watch(list, watch) => return self.watch(stream, &list, watch, cuts),
                Came::Log(every, tells) => return self.log(stream, every, &*tells, cuts),
            }
        }
        Ok(())
    }

    fn log(
        &self,
        stream: &mut TcpStream,
        every: Duration,
        tells: &(dyn Fn(usize) -> Vec<u8> + Send + Sync),
        cuts: u64,
    ) -> io::Result<()> {
        stream.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n",
        )?;
        for many in 0.. {
            let said = tells(many);
            if !said.is_empty() {
                write!(stream, "{:x}\r\n", said.len())?;
                stream.write_all(&said)?;
                stream.write_all(b"\r\n")?;
            }
            std::thread::sleep(every);
            let state = self.lock();
            if state.is_over || state.cuts != cuts || is_gone(stream) {
                break;
            }
        }
        Ok(())
    }

    fn watch(
        &self,
        stream: &mut TcpStream,
        list: &str,
        mut watch: Watch,
        cuts: u64,
    ) -> io::Result<()> {
        stream.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n",
        )?;
        self.lock().watches += 1;
        let said = self.tell(stream, list, &mut watch, cuts);
        self.lock().watches -= 1;
        said
    }

    fn tell(
        &self,
        stream: &mut TcpStream,
        list: &str,
        watch: &mut Watch,
        cuts: u64,
    ) -> io::Result<()> {
        let until = Instant::now() + Duration::from_secs(watch.seconds);
        let ends = self.lock().ends;
        loop {
            let state = self.lock();
            if state.is_over || state.cuts != cuts {
                return Ok(());
            }
            let is_over = state.ends != ends || Instant::now() >= until;
            let said = state.lists.get(list).map(|list| list.tell(watch)).unwrap_or_default();
            if said.is_empty() {
                // Whether they went is only seen by looking.
                let short = Duration::from_millis(20);
                drop(self.changed.wait_timeout(state, short));
                if is_gone(stream) {
                    return Ok(());
                }
            } else {
                drop(state);
                write!(stream, "{:x}\r\n", said.len())?;
                stream.write_all(&said)?;
                stream.write_all(b"\r\n")?;
            }
            if is_over {
                return stream.write_all(b"0\r\n\r\n");
            }
        }
    }
}

enum Came {
    Reply(Reply),
    /// Of the list at this path.
    Watch(String, Watch),
    Log(Duration, Tells),
}

impl State {
    fn takes(&self, asked: &Asked) -> Option<Takes> {
        let path = asked.path.split('?').next().unwrap_or_default();
        let mut takes = self.takes.iter().rev();
        let found = takes.find(|it| (&*it.0, &*it.1) == (&*asked.method, path));
        found.map(|it| it.2.clone())
    }

    fn answer(&self, asked: &Asked) -> Came {
        if asked.method != "GET" {
            return Came::Reply(Reply::json(405, refusal(405, "MethodNotAllowed")));
        }
        let mut tells = self.tells.iter().rev();
        if asked.path.contains("follow=true")
            && let Some(it) = tells.find(|it| asked.path.starts_with(&it.0))
        {
            return Came::Log(it.1, it.2.clone());
        }
        if let Some((_, reply)) =
            self.says.iter().rev().find(|(path, _)| asked.path.starts_with(path))
        {
            return Came::Reply(reply.clone());
        }
        if let Some((_, makes)) =
            self.makes.iter().rev().find(|(path, _)| asked.path.starts_with(path))
        {
            return Came::Reply(makes(&asked.path));
        }
        let missing = || Came::Reply(Reply::json(404, refusal(404, "NotFound")));
        let path = asked.path.split('?').next().unwrap_or_default();
        let list = match path.split_once("/namespaces/") {
            Some((group, rest)) => match rest.split_once('/') {
                Some((_, kind)) => format!("{group}/{kind}"),
                None => path.to_owned(),
            },
            None => path.to_owned(),
        };
        if let Some(objects) = self.lists.get(&list) {
            return match objects.answer(&asked.path) {
                Answer::Whole(code, body) => Came::Reply(Reply::json(code, body)),
                Answer::Watch(watch) => Came::Watch(list, watch),
            };
        }
        let accept = asked.headers.get("accept").map_or("", String::as_str);
        match self.api.as_ref().map(|api| api.answer(path, accept)) {
            Some((404, _)) | None => missing(),
            Some((code, body)) => Came::Reply(Reply::json(code, body.to_string())),
        }
    }
}

/// The next request; `None` when they are done.
fn read(reader: &mut BufReader<TcpStream>) -> io::Result<Option<Asked>> {
    let mut first = String::new();
    if reader.read_line(&mut first)? == 0 {
        return Ok(None);
    }
    let mut words = first.split_whitespace().map(str::to_owned);
    let (Some(method), Some(path)) = (words.next(), words.next()) else { return Ok(None) };
    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let Some((name, value)) = line.trim_end().split_once(':') else { break };
        headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
    }
    let length = headers.get("content-length").and_then(|length| length.parse().ok());
    let mut body = Vec::new();
    reader.by_ref().take(length.unwrap_or(0)).read_to_end(&mut body)?;
    Ok(Some(Asked { method, path, headers, body }))
}

fn write(stream: &mut TcpStream, reply: &Reply) -> io::Result<()> {
    let Reply { code, content_type, retry_after, body } = reply;
    let asks = retry_after.map(|asks| format!("Retry-After: {asks}\r\n")).unwrap_or_default();
    let length = body.len();
    let head = format!(
        "HTTP/1.1 {code} Made up\r\nContent-Type: {content_type}\r\n{asks}Content-Length: {length}\r\n\r\n"
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)
}

fn is_gone(stream: &TcpStream) -> bool {
    let _ = stream.set_nonblocking(true);
    let looked = stream.peek(&mut [0]);
    let _ = stream.set_nonblocking(false);
    match looked {
        Ok(read) => read == 0,
        Err(error) => error.kind() != io::ErrorKind::WouldBlock,
    }
}
