//! The sync server of the app's tests, behind a real port, with an account and one vault.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::Command,
    sync::Arc,
    thread,
    time::Duration,
};

use secrets::{MemorySecrets, Password};
use sync::{VaultId, wire::EncryptionMode};
use sync_client::{
    AgentFolders, AgentGrant, AgentMode, Client, ClientOptions, DeviceInfo, Method, NewVault,
    Request, SystemClock, Transport, VaultFiles,
};
use sync_test_server::TestServer;
use tempfile::TempDir;

const HEADERS: &[&str] = &[
    "Authorization",
    "Content-Type",
    "X-Base-Version",
    "X-Device-ID",
    "X-File-Path",
    "X-File-Path-Encoding",
    "X-Local-Hash",
];

pub struct Cloud {
    pub server: TestServer,
    pub owner: Client,
    pub files: VaultFiles,
    pub id: String,
    line: String,
    pub home: TempDir,
}

pub struct Answer {
    pub is_good: bool,
    pub text: String,
}

impl Cloud {
    pub fn new(mode: AgentMode, folders: AgentFolders) -> Self {
        let clock = Arc::new(SystemClock);
        let server = TestServer::new(clock.clone());
        let owner = Client::new(ClientOptions {
            server: serve(server.clone()).parse().unwrap(),
            device: DeviceInfo {
                name: "Mac".to_owned(),
                kind: "macos".to_owned(),
            },
            transport: Arc::new(server.clone()),
            secrets: Arc::new(MemorySecrets::default()),
            clock,
        });
        let password = Password::new("correct horse battery".to_owned());
        owner.register("ada@example.org", &password, "Ada").unwrap();
        let vault = VaultId::new("vault");
        owner
            .create_vault(&NewVault {
                id: &vault,
                name: "Notes",
                encryption_mode: EncryptionMode::EndToEnd,
                team: None,
            })
            .unwrap();
        let key = owner.create_vault_key(&vault).unwrap();
        let grant = AgentGrant {
            name: "Cloud".to_owned(),
            mode,
            folders,
            memory_folder: "Memory/".to_owned(),
        };
        let created = owner.create_agent_access(&vault, &grant, &key).unwrap();
        Self {
            server,
            files: VaultFiles::new(owner.clone(), vault, key),
            owner,
            id: created.access.id,
            line: created.line.to_string(),
            home: tempfile::tempdir().unwrap(),
        }
    }

    pub fn write(&self, path: &str, text: &str) {
        self.files
            .upload(&path.parse().unwrap(), text.as_bytes(), None)
            .unwrap();
    }

    pub fn text(&self, path: &str) -> Option<String> {
        let content = self.files.download(&path.parse().unwrap(), None).ok()?;
        Some(String::from_utf8(content.bytes).unwrap())
    }

    pub fn temporary(&self) -> std::path::PathBuf {
        self.home.path().join("temporary")
    }

    pub fn cache(&self) -> std::path::PathBuf {
        self.home
            .path()
            .join("cache/pitaya")
            .join(format!("agent-{}", self.id))
    }

    pub fn run(&self, words: &[&str]) -> Answer {
        std::fs::create_dir_all(self.temporary()).unwrap();
        let temporary = self.temporary();
        let cache = self.home.path().join("cache");
        let output = Command::new(env!("CARGO_BIN_EXE_pitaya"))
            .args(words)
            .args(["--agent", "cloud"])
            .env("PITAYA_AGENT", &self.line)
            .env("no_proxy", "127.0.0.1")
            .env("XDG_CACHE_HOME", &cache)
            .env("LOCALAPPDATA", &cache)
            .envs(["TMPDIR", "TMP", "TEMP"].map(|name| (name, Path::new(&temporary))))
            .output()
            .unwrap();
        let mut text = String::from_utf8(output.stdout).unwrap();
        text.push_str(&String::from_utf8(output.stderr).unwrap());
        Answer {
            is_good: output.status.success(),
            text,
        }
    }

    pub fn good(&self, words: &[&str]) -> String {
        let answer = self.run(words);
        assert!(answer.is_good, "{}", answer.text);
        answer.text
    }

    pub fn bad(&self, words: &[&str]) -> String {
        let answer = self.run(words);
        assert!(!answer.is_good, "{}", answer.text);
        answer.text
    }
}

fn serve(server: TestServer) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let to = address.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let (server, to) = (server.clone(), to.clone());
            thread::spawn(move || answer(stream.unwrap(), &server, &to));
        }
    });
    address
}

fn answer(mut stream: TcpStream, server: &TestServer, address: &str) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut start = String::new();
    reader.read_line(&mut start).unwrap();
    let mut words = start.split_whitespace();
    let method = match words.next() {
        Some("GET") => Method::Get,
        Some("POST") => Method::Post,
        Some("PUT") => Method::Put,
        Some("PATCH") => Method::Patch,
        Some("DELETE") => Method::Delete,
        _ => return,
    };
    let target = words.next().unwrap_or_default().to_owned();
    let (mut headers, mut length) = (Vec::new(), 0);
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let Some((name, value)) = line.trim().split_once(':') else {
            break;
        };
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap();
        }
        let known = HEADERS
            .iter()
            .find(|known| known.eq_ignore_ascii_case(name));
        headers.extend(known.map(|known| (*known, value.trim().to_owned().into())));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let mut response = server
        .send(Request {
            method,
            url: format!("{address}{target}"),
            headers,
            body: (length > 0).then(|| body.into()),
            timeout: Duration::from_secs(5),
        })
        .unwrap();
    let mut body = Vec::new();
    response.body.read_to_end(&mut body).unwrap();
    let mut head = format!(
        "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status,
        body.len()
    );
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    stream.write_all(format!("{head}\r\n").as_bytes()).unwrap();
    stream.write_all(&body).unwrap();
}
