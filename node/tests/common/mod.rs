//! 統合テスト共通ヘルパ: serve プロセスの起動と、curl が組み立てる形の
//! 生 HTTP/1.1 クライアント(should/0138)。
// 統合テストクレートごとに個別コンパイルされ、どのクレートも全ヘルパは使わないため。
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, ChildStderr, Command, Stdio};
use std::sync::{Arc, Mutex};

pub struct Server {
    pub child: Child,
    pub address: String,
    pub dir: PathBuf,
    /// Drop 時にディレクトリを消すか(再起動テストでは残す)。
    pub remove_dir_on_drop: bool,
    /// 捕まえた標準エラー(start_server_capturing_stderr で起こしたときだけ)。
    pub stderr: Option<ChildStderr>,
}

/// 停止の応答を待つ期限。serve は停止の要求に即答する(応答を書いてから終わる)。
const SHUTDOWN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// 正常終了を頼む(応答を読み切ってから閉じる)。200 で受け付けられたら Ok、断られた・
/// 答えが無いなら理由を Err で返す(主の口の門に断られて、終了待ちのまま止まらないように、
/// 応答の番号と期限を見る)。Drop と finish が同じ手順を通る(should/0135)。
fn ask_for_shutdown(address: &str) -> Result<(), String> {
    let mut stream = TcpStream::connect(address).map_err(|e| format!("接続できない: {e}"))?;
    stream.set_read_timeout(Some(SHUTDOWN_TIMEOUT)).map_err(|e| e.to_string())?;
    let head = format!(
        "POST /v1/admin/shutdown HTTP/1.1\r\nHost: {address}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(head.as_bytes()).map_err(|e| format!("送れない: {e}"))?;
    let mut response = Vec::new();
    let _ = stream.read_to_end(&mut response);
    let text = String::from_utf8_lossy(&response);
    match text.split(' ').nth(1) {
        Some("200") => Ok(()),
        _ => Err(format!("停止の要求が受け付けられなかった: {text:?}")),
    }
}

impl Server {
    /// 正常終了させ、標準エラーを読み切って返す(ログファイルとの突き合わせに使う)。
    /// 呼ぶ前に remove_dir_on_drop を false にしておけば、終了後のデータディレクトリを
    /// 読める。
    pub fn finish(mut self) -> String {
        let mut stderr = self.stderr.take().expect("標準エラーを捕まえて起こしていない");
        if let Err(reason) = ask_for_shutdown(&self.address) {
            let _ = self.child.kill();
            panic!("serve を止められない: {reason}");
        }
        let _ = self.child.wait();
        let mut text = String::new();
        stderr.read_to_string(&mut text).expect("read stderr");
        text
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // まず正常終了を頼む(カバレッジのプロファイル書き出しは正常終了でのみ起きる)。
        // 期限内に終わらなければ kill に切り替える。
        let asked = ask_for_shutdown(&self.address);
        if let Err(reason) = &asked {
            eprintln!("serve {} の停止を頼めない({reason})ので kill する", self.address);
        }
        if asked.is_ok() {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while std::time::Instant::now() < deadline {
                match self.child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) => std::thread::yield_now(),
                    Err(_) => break,
                }
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if self.remove_dir_on_drop {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

/// PDF テストの前提確認。pdftotext が無い環境では黙って飛ばさず、導入手順を示して
/// 失敗する(docs/design/TESTING.md の外部コマンドの規約。openssl_interop と同じ扱い)。
pub fn require_pdftotext() {
    if let Err(error) = Command::new("pdftotext").arg("-v").output() {
        panic!(
            "PDF 取り込みのテストには pdftotext コマンドが必要({error})。\
             導入例(sudo なし): apt-get download poppler-utils と dpkg -x で \
             ~/opt/poppler/ へ展開し、PATH の通ったディレクトリへ symlink を置く。\
             libpoppler の無い機械ではライブラリ側も同じ手順で展開して \
             LD_LIBRARY_PATH を通す"
        );
    }
}

/// URL からの取り込みのテストの前提確認。curl が無い環境では黙って飛ばさず、導入手順を
/// 示して失敗する(require_pdftotext と同じ扱い。should/0128)。
pub fn require_curl() {
    if let Err(error) = Command::new("curl").arg("--version").output() {
        panic!(
            "URL からの取り込みのテストには curl コマンドが必要({error})。\
             導入例: apt-get install curl(Debian/Ubuntu)。sudo なしなら apt-get download curl と \
             dpkg -x で ~/opt/curl/ へ展開し、PATH の通ったディレクトリへ symlink を置く"
        );
    }
}

/// ページの写しのテストの前提確認。poppler 一式(pdftoppm・pdftocairo)が無い環境では
/// 黙って飛ばさず、導入手順を示して失敗する(require_pdftotext と同じ扱い。飛ばして緑に
/// すると、検証したのか検証を諦めたのかが結果から区別できなくなる)。
///
/// 探索は本番と同じ道(uniqnode::rendition::located_tool)を通す。この機械では PATH に
/// pdftotext だけを symlink してあり、pdftoppm は pdftotext の実体の隣にしかない。
/// Command::new("pdftoppm") で確かめると、serve は見つけられるのにテストだけが落ちる。
pub fn require_poppler() {
    require_pdftotext();
    for tool in [uniqnode::rendition::Tool::Pdftoppm, uniqnode::rendition::Tool::Pdftocairo] {
        if let Err(error) = uniqnode::rendition::located_tool(tool) {
            panic!("ページの写しのテストには poppler 一式が必要: {error}");
        }
    }
}

/// 埋め込みのテストの前提確認。埋め込みサーバが無い環境では黙って飛ばさず、起動の手順を
/// 示して失敗する(docs/design/TESTING.md の外部コマンドの規約。require_pdftotext と同じ
/// 扱い)。飛ばして緑にすると、検証したのか検証を諦めたのかが結果から区別できなくなる。
///
/// 生存の判定は実際に 1 本埋め込んでみることで行う。GET /v1/models の capabilities は
/// この llama.cpp の版では常に ["completion"] を返し、埋め込みに対応しているかどうかの
/// 判定に使えない(実測)ためである(should/0116: 設定ではなく観測された効果で確かめる)。
pub fn require_embedding_server() -> uniqnode::embed::Embedder {
    let embedder = uniqnode::embed::Embedder::new(
        uniqnode::embed::DEFAULT_EMBEDDING_URL,
        uniqnode::embed::DEFAULT_EMBEDDER_ID,
    )
    .expect("既定の埋め込み設定");
    if let Err(error) = embedder.embed_query("疎通確認") {
        panic!(
            "埋め込みのテストには {} で待ち受ける埋め込みサーバが必要({error})。\
             起動例: llama-server --model /work2/llm/models/bge-m3/bge-m3-FP16.gguf \
             --host 127.0.0.1 --port 8083 --embeddings --pooling cls --embd-normalize 2 \
             -ngl 99 --ctx-size 8192 --parallel 4 --batch-size 2048 --ubatch-size 2048",
            embedder.endpoint()
        );
    }
    embedder
}

pub fn unique_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("uniqnode-test-{}-{name}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }
    dir
}

pub fn start_server_at(dir: PathBuf) -> Server {
    start_server_at_with(dir, &[], &[], false)
}

/// 標準エラーを捕まえて起こす(ログファイルの内容と突き合わせるテスト用)。捕まえた
/// 標準エラーは Server::finish で読み切る。
pub fn start_server_capturing_stderr(name: &str, args: &[&str]) -> Server {
    start_server_at_with(unique_dir(name), &[], args, true)
}

/// 環境変数を差し替えて serve を起動する(PATH を空にして pdftotext 不在の環境を
/// 再現する用)。
pub fn start_server_with_env(name: &str, envs: &[(&str, &str)]) -> Server {
    start_server_at_with(unique_dir(name), envs, &[], false)
}

/// 環境変数と引数を与え、標準エラーを捕まえて起こす(XDG_STATE_HOME を差し替えて
/// ログの倒れ先を観測するテスト用)。
pub fn start_server_capturing_stderr_with_env(
    name: &str,
    envs: &[(&str, &str)],
    args: &[&str],
) -> Server {
    start_server_at_with(unique_dir(name), envs, args, true)
}

/// 既存のディレクトリに対して環境変数を差し替えて起動する(gc のテスト用の口を開けて、
/// 孤児を仕込んだストアを使い回す用)。
pub fn start_server_at_with_env(dir: PathBuf, envs: &[(&str, &str)]) -> Server {
    start_server_at_with(dir, envs, &[], false)
}

/// serve に追加の引数を与えて起動する(--embed など)。
pub fn start_server_with_args(name: &str, args: &[&str]) -> Server {
    start_server_at_with(unique_dir(name), &[], args, false)
}

/// 既存のディレクトリに対して追加の引数つきで起動する(取り込み済みのストアを
/// 使い回すテスト用)。
pub fn start_server_at_with_args(dir: PathBuf, args: &[&str]) -> Server {
    let mut server = start_server_at_with(dir, &[], args, false);
    server.remove_dir_on_drop = false;
    server
}

fn start_server_at_with(
    dir: PathBuf,
    envs: &[(&str, &str)],
    args: &[&str],
    capture_stderr: bool,
) -> Server {
    let mut command = Command::new(env!("CARGO_BIN_EXE_uniqnode"));
    for (key, value) in envs {
        command.env(key, value);
    }
    let mut child = command
        .args(["serve", dir.to_str().expect("utf-8"), "127.0.0.1:0"])
        .args(args)
        .stdout(Stdio::piped())
        .stderr(if capture_stderr { Stdio::piped() } else { Stdio::inherit() })
        .spawn()
        .expect("spawn serve");
    let stderr = child.stderr.take();
    let stdout = child.stdout.take().expect("stdout");
    let mut line = String::new();
    BufReader::new(stdout).read_line(&mut line).expect("read listening line");
    let address = line
        .trim()
        .strip_prefix("listening on ")
        .expect("listening line")
        .to_string();
    Server { child, address, dir, remove_dir_on_drop: true, stderr }
}

pub fn start_server(name: &str) -> Server {
    start_server_at(unique_dir(name))
}

pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    /// 名乗られた Content-Type(ヘッダが無ければ空)。ページの写しは何であるかを
    /// 型で名乗るので、本文だけでなくヘッダも検証の対象になる。
    pub content_type: String,
    /// 名乗られた Content-Security-Policy(ヘッダが無ければ空)。取り込んだ紙面を
    /// 砂場で描かせるマークなので、これも検証の対象になる。
    pub content_security_policy: String,
}

pub fn read_response<R: BufRead>(reader: &mut R) -> HttpResponse {
    try_read_response(reader).unwrap_or_else(|e| panic!("応答を読めない: {e}"))
}

/// read_response と同じだが、読めない(切断・期限切れ・形の崩れ)を Err で返す。
pub fn try_read_response<R: BufRead>(reader: &mut R) -> std::io::Result<HttpResponse> {
    let malformed = |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, what.to_string());
    let mut status_line = String::new();
    if reader.read_line(&mut status_line)? == 0 {
        return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "応答の前に閉じられた"));
    }
    let status: u16 = status_line
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| malformed(&format!("状態行を読めない: {status_line:?}")))?;
    let mut content_length = 0usize;
    let mut content_type = String::new();
    let mut content_security_policy = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "ヘッダの途中で閉じられた"));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().map_err(|_| malformed("Content-Length を読めない"))?;
            }
            if name.trim().eq_ignore_ascii_case("content-type") {
                content_type = value.trim().to_string();
            }
            if name.trim().eq_ignore_ascii_case("content-security-policy") {
                content_security_policy = value.trim().to_string();
            }
        }
    }
    let mut body = vec![0u8; content_length];
    reader.read_exact(&mut body)?;
    Ok(HttpResponse { status, body, content_type, content_security_policy })
}

pub fn simple(address: &str, method: &str, path: &str, body: &[u8]) -> HttpResponse {
    with_headers(address, method, path, &[], body)
}

/// 本文を持つ要求に付ける Content-Type。curl で主の口を叩くときに -H で渡す型と同じ決め方で、
/// 生のバイト列を読む道(オブジェクトの投入と文書の PUT)は application/octet-stream、他は
/// application/json(docs/plan/API_AUTH.md の道ごとの型)。本文の無い要求には付けない。
pub fn content_type_for(method: &str, path: &str, body: &[u8]) -> Option<&'static str> {
    if body.is_empty() {
        return None;
    }
    let raw = (method == "POST" && path == "/v1/objects")
        || (method == "PUT" && path.starts_with("/v1/collections/"));
    Some(if raw { "application/octet-stream" } else { "application/json" })
}

/// simple と同じ組み立てで、追加の要求ヘッダを添える(読み口の X-Uniqnode-Task など。
/// curl の -H に当たる)。ヘッダ名はそのまま送る(受け側が小文字化する)。Host は接続先の
/// address(curl が URL から組むのと同じ)で、Content-Type は content_type_for の型を、
/// headers に Content-Type が無いときだけ付ける。
pub fn with_headers(
    address: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> HttpResponse {
    let stream = TcpStream::connect(address).expect("connect");
    exchange(stream, address, method, path, headers, body)
}

/// simple と同じだが、全体を絶対の期限 deadline の内に収める。期限が切れたら理由を言って
/// 失敗する(呼び手の Server は Drop で子を止めて刈り取る)。
pub fn simple_within(address: &str, method: &str, path: &str, body: &[u8], deadline: std::time::Instant) -> HttpResponse {
    try_simple_within(address, method, path, body, deadline)
        .unwrap_or_else(|e| panic!("{address} への {method} {path} が期限の内に終わらない: {e}"))
}

/// simple_within と同じだが、繋げない・応答の無いまま閉じられた・期限切れを Err で返す。
/// 接続・各回の書き・各回の読みの前に、期限までの残りを測り直してその I/O の期限にする。
pub fn try_simple_within(
    address: &str,
    method: &str,
    path: &str,
    body: &[u8],
    deadline: std::time::Instant,
) -> std::io::Result<HttpResponse> {
    use std::net::ToSocketAddrs;
    let target = address
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "アドレスが無い"))?;
    let stream = TcpStream::connect_timeout(&target, remaining(deadline)?)?;
    let mut stream = BufReader::new(DeadlineStream { stream, deadline });
    write_request(stream.get_mut(), address, method, path, &[], body)?;
    try_read_response(&mut stream)
}

/// 期限までの残り。過ぎていれば TimedOut。
fn remaining(deadline: std::time::Instant) -> std::io::Result<std::time::Duration> {
    deadline
        .checked_duration_since(std::time::Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::TimedOut, "期限が切れた"))
}

/// 読み書きのたびに、絶対の期限までの残りをその回の期限に置く TcpStream。
struct DeadlineStream {
    stream: TcpStream,
    deadline: std::time::Instant,
}

impl Read for DeadlineStream {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.stream.set_read_timeout(Some(remaining(self.deadline)?))?;
        self.stream.read(buffer)
    }
}

impl Write for DeadlineStream {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.stream.set_write_timeout(Some(remaining(self.deadline)?))?;
        self.stream.write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.stream.flush()
    }
}

fn exchange(
    mut stream: TcpStream,
    address: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> HttpResponse {
    write_request(&mut stream, address, method, path, headers, body).expect("write request");
    let mut reader = BufReader::new(stream);
    read_response(&mut reader)
}

/// curl の形の要求(Connection: close)を書く。
fn write_request<W: Write>(
    stream: &mut W,
    address: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> std::io::Result<()> {
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {address}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    let named = headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("content-type"));
    if let (false, Some(content_type)) = (named, content_type_for(method, path, body)) {
        head.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)
}

pub fn body_text(response: &HttpResponse) -> String {
    String::from_utf8(response.body.clone()).expect("utf-8 body")
}

/// 応答 JSON から "key":"value" の value を取り出す(テスト用の素朴な抽出)。
pub fn json_text_field(text: &str, key: &str) -> Option<String> {
    text.split(&format!("\"{key}\":\""))
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .map(|s| s.to_string())
}

/// 応答 JSON から "key":<integer> を取り出す。
pub fn json_integer_field(text: &str, key: &str) -> Option<i64> {
    let rest = text.split(&format!("\"{key}\":")).nth(1)?;
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits.parse().ok()
}

pub fn put_object(address: &str, bytes: &[u8]) -> String {
    let response = simple(address, "POST", "/v1/objects", bytes);
    assert!(
        response.status == 200 || response.status == 201,
        "put failed: {} {}",
        response.status,
        body_text(&response)
    );
    json_text_field(&body_text(&response), "id").expect("id in response")
}

pub fn put_ref(address: &str, path: &str, target: Option<&str>) {
    let body = match target {
        Some(t) => format!("{{\"target\":\"{t}\"}}"),
        None => "{\"target\":null}".to_string(),
    };
    let response = simple(address, "PUT", &format!("/v1/refs/{path}"), body.as_bytes());
    assert_eq!(response.status, 200, "{}", body_text(&response));
}

// ---- 取りに行かせる相手(URL からの取り込みのテスト用の小さな HTTP サーバ) ----

/// 相手が返す 1 件。
#[derive(Clone)]
pub struct Canned {
    pub status: u16,
    pub content_type: Option<&'static str>,
    pub body: Vec<u8>,
    pub location: Option<String>,
}

impl Canned {
    pub fn ok(content_type: Option<&'static str>, body: &[u8]) -> Canned {
        Canned {
            status: 200,
            content_type,
            body: body.to_vec(),
            location: None,
        }
    }
    pub fn redirect(status: u16, location: &str) -> Canned {
        Canned {
            status,
            content_type: None,
            body: Vec::new(),
            location: Some(location.to_string()),
        }
    }
}

/// 127.0.0.1 の別ポートで待つ小さな HTTP サーバ。パスごとに決めた応答を返し、受けた要求の
/// 頭(要求行とヘッダ)を記録する(curl が実際に何を送ったかを検査する。should/0138)。
/// 知らないパスは 404。応答ごとに接続を閉じる。URL からの取り込み(tests/fetch.rs)と
/// MCP の fetch_url(tests/mcp.rs)が共用する。網には出ない。
pub struct TestSite {
    pub address: String,
    routes: Arc<Mutex<BTreeMap<String, Canned>>>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl TestSite {
    pub fn start(routes: Vec<(&str, Canned)>) -> TestSite {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test site");
        let address = listener.local_addr().expect("addr").to_string();
        let routes: Arc<Mutex<BTreeMap<String, Canned>>> = Arc::new(Mutex::new(
            routes
                .into_iter()
                .map(|(path, canned)| (path.to_string(), canned))
                .collect(),
        ));
        let requests: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let (routes_for_thread, requests_for_thread) = (routes.clone(), requests.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let (routes, requests) = (routes_for_thread.clone(), requests_for_thread.clone());
                std::thread::spawn(move || answer(stream, &routes, &requests));
            }
        });
        TestSite {
            address,
            routes,
            requests,
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    /// 応答を差し替える(同じ URL の 2 回目が別の内容になる場合を作る)。
    pub fn set(&self, path: &str, canned: Canned) {
        self.routes
            .lock()
            .expect("lock")
            .insert(path.to_string(), canned);
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().expect("lock").clone()
    }
}

fn answer(
    stream: TcpStream,
    routes: &Mutex<BTreeMap<String, Canned>>,
    requests: &Mutex<Vec<String>>,
) {
    let mut reader = BufReader::new(stream.try_clone().expect("clone"));
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if line.trim_end_matches(['\r', '\n']).is_empty() {
            break;
        }
        head.push_str(&line);
    }
    requests.lock().expect("lock").push(head.clone());
    let path = head
        .lines()
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .unwrap_or("/")
        .to_string();
    let canned = routes
        .lock()
        .expect("lock")
        .get(&path)
        .cloned()
        .unwrap_or(Canned {
            status: 404,
            content_type: Some("text/plain"),
            body: b"not found".to_vec(),
            location: None,
        });
    let mut response = format!(
        "HTTP/1.1 {} Test\r\nContent-Length: {}\r\nConnection: close\r\n",
        canned.status,
        canned.body.len()
    );
    if let Some(content_type) = canned.content_type {
        response.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    if let Some(location) = &canned.location {
        response.push_str(&format!("Location: {location}\r\n"));
    }
    response.push_str("\r\n");
    let mut writer = stream;
    let _ = writer.write_all(response.as_bytes());
    let _ = writer.write_all(&canned.body);
    let _ = writer.flush();
}

/// 127.0.0.1 の別ポートで待つ偽の埋め込みサーバ。llama-server の POST /v1/embeddings と同じ形の応答を
/// 返し、ベクトルは入力の文字だけで決まる(同じ入力には必ず同じベクトルを返す)。serve と埋め込みサーバの
/// やり取り(片方の経路だけで結果を作ったことを応答に書くこと、書き込みの後に欠けたベクトルを補うこと)を、
/// 実際の埋め込みモデルなしに CI で確かめるためのもので、順位の質は見ない(順位を見るテストは実際の
/// サーバを要求し、`#[ignore]` にしてある。docs/design/TESTING.md)。応答ごとに接続を閉じる。
pub struct FakeEmbedder {
    pub address: String,
    requests: Arc<Mutex<usize>>,
}

impl FakeEmbedder {
    pub fn start() -> FakeEmbedder {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake embedder");
        let address = listener.local_addr().expect("addr").to_string();
        let requests = Arc::new(Mutex::new(0usize));
        let counted = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let counted = counted.clone();
                std::thread::spawn(move || {
                    if answer_embeddings(stream) {
                        *counted.lock().expect("lock") += 1;
                    }
                });
            }
        });
        FakeEmbedder { address, requests }
    }

    /// serve の `--embed` に渡す URL。
    pub fn url(&self) -> String {
        format!("http://{}/v1/embeddings", self.address)
    }

    /// 答えた要求の件数。serve が実際にこのサーバへ埋め込みを求めたことを、テストが検証するのに使う。
    pub fn requests(&self) -> usize {
        *self.requests.lock().expect("lock")
    }
}

/// 文字ごとに、その符号位置で決まる次元へ 1 を足し、長さ 1 に揃える。文字の無い入力は最初の次元だけを持つ。
pub fn fake_vector(text: &str) -> Vec<f32> {
    let dimension = uniqnode::embed::DEFAULT_EMBEDDING_DIMENSION;
    let mut vector = vec![0.0f32; dimension];
    for c in text.chars() {
        vector[c as usize % dimension] += 1.0;
    }
    let norm = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm == 0.0 {
        vector[0] = 1.0;
    } else {
        vector.iter_mut().for_each(|x| *x /= norm);
    }
    vector
}

/// 要求を 1 本読んで答える。答えた(要求が読めた)なら true。
fn answer_embeddings(stream: TcpStream) -> bool {
    let mut reader = BufReader::new(stream.try_clone().expect("clone"));
    let mut length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return false;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0u8; length];
    if reader.read_exact(&mut body).is_err() {
        return false;
    }
    let inputs: Vec<String> = match uniqnode::json::Json::parse(&String::from_utf8_lossy(&body)) {
        Ok(uniqnode::json::Json::Object(fields)) => match fields.into_iter().find(|(n, _)| n == "input") {
            Some((_, uniqnode::json::Json::Array(items))) => items
                .into_iter()
                .filter_map(|item| match item {
                    uniqnode::json::Json::Text(text) => Some(text),
                    _ => None,
                })
                .collect(),
            Some((_, uniqnode::json::Json::Text(text))) => vec![text],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let data: Vec<String> = inputs
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let numbers: Vec<String> = fake_vector(text).iter().map(|x| format!("{x}")).collect();
            format!("{{\"index\":{index},\"embedding\":[{}]}}", numbers.join(","))
        })
        .collect();
    let body = format!("{{\"data\":[{}],\"model\":\"fake\"}}", data.join(","));
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut writer = stream;
    let _ = writer.write_all(response.as_bytes());
    let _ = writer.flush();
    true
}
