//! Runs the KeyCode agent hidden in the background and talks to it over its local connection.

use eframe::egui;
use serde_json::Value;
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, ErrorKind},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, mpsc::{Receiver, Sender, TryRecvError, channel}},
    thread,
    time::Duration,
};
use tungstenite::{Message, client::IntoClientRequest};

pub enum Event {
    Message(Value),
    /// The agent stopped, with the last thing it said.
    Stopped(String),
}

pub struct Engine {
    outgoing: Sender<Value>,
    incoming: Receiver<Event>,
    pub child: Option<Child>,
    /// The agent exits when this closes, even if this window crashes.
    pub stdin: Option<ChildStdin>,
}

impl Engine {
    pub fn start(folder: &Path, home: &Path, ctx: &egui::Context) -> Result<Self, String> {
        let (node, script) = locate()?;
        let mut command = Command::new(&node);
        command.arg(script).args(["remote", "--exit-with-stdin"]).current_dir(folder).env("KEYCODE_HOME", home)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
        let mut child = command.spawn().map_err(|e| match e.kind() {
            ErrorKind::NotFound => "Node.js 22 or newer is needed and wasn't found. Install it from https://nodejs.org, then try again.".into(),
            _ => format!("Couldn't start the agent: {e}"),
        })?;
        let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take().unwrap(), child.stderr.take().unwrap());

        let errors = Arc::new(Mutex::new(VecDeque::new()));
        let tail = errors.clone();
        let reader = thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let mut tail = tail.lock().unwrap();
                tail.push_back(line);
                if tail.len() > 20 { tail.pop_front(); }
            }
        });
        let (outgoing, to_send) = channel();
        let (events, incoming) = channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let mut lines = BufReader::new(stdout).lines().map_while(Result::ok);
            let address = lines.find_map(|l| l.strip_prefix("Remote Control: ").map(String::from));
            // Keep reading, or the agent blocks once the pipe is full.
            thread::spawn(move || lines.for_each(drop));
            let result = address.map_or(Ok(()), |a| talk(&a, &to_send, &events, &ctx));
            let message = match result {
                Err(e) => e,
                Ok(()) => {
                    let _ = reader.join();
                    errors.lock().unwrap().iter().cloned().collect::<Vec<_>>().join("\n")
                }
            };
            let _ = events.send(Event::Stopped(message));
            ctx.request_repaint();
        });
        Ok(Self { outgoing, incoming, child: Some(child), stdin })
    }

    pub fn send(&self, message: Value) {
        // A closed channel means the agent stopped; that arrives as an event.
        let _ = self.outgoing.send(message);
    }

    pub fn poll(&self) -> Option<Event> {
        self.incoming.try_recv().ok()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let Some(mut child) = self.child.take() else { return };
        thread::spawn(move || {
            for _ in 0..50 {
                if !matches!(child.try_wait(), Ok(None)) { return; }
                thread::sleep(Duration::from_millis(100));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}

fn talk(address: &str, outgoing: &Receiver<Value>, events: &Sender<Event>, ctx: &egui::Context) -> Result<(), String> {
    let failed = |e: &dyn std::fmt::Display| format!("Lost the connection to the agent: {e}");
    let (base, token) = address.trim().split_once("/#token=").ok_or("The agent gave an unexpected address")?;
    let host = base.strip_prefix("http://").ok_or("The agent gave an unexpected address")?;
    let mut request = format!("ws://{host}/").into_client_request().map_err(|e| failed(&e))?;
    let bearer = format!("Bearer {token}").parse().map_err(|_| "The agent gave an unexpected token")?;
    request.headers_mut().insert("authorization", bearer);
    let stream = TcpStream::connect(host).map_err(|e| failed(&e))?;
    let (mut socket, _) = tungstenite::client(request, stream).map_err(|e| failed(&e))?;
    socket.get_ref().set_read_timeout(Some(Duration::from_millis(25))).map_err(|e| failed(&e))?;
    loop {
        loop {
            match outgoing.try_recv() {
                Ok(value) => socket.send(Message::text(value.to_string())).map_err(|e| failed(&e))?,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                if let Ok(value) = serde_json::from_str(&text) {
                    if events.send(Event::Message(value)).is_err() { return Ok(()); }
                    ctx.request_repaint();
                }
            }
            Ok(Message::Close(_)) | Err(tungstenite::Error::ConnectionClosed) => return Ok(()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Err(failed(&e)),
        }
    }
}

/// Finds Node.js and the agent: bundled next to the window, or in the repository it was built from.
fn locate() -> Result<(PathBuf, PathBuf), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().unwrap_or(Path::new("."));
    let bundled = dir.join(if cfg!(windows) { "node.exe" } else { "node" });
    let node = if bundled.is_file() { bundled } else { "node".into() };
    let packaged = dir.join("app/node_modules/keycode-ai/dist/cli/index.js");
    let script = if packaged.is_file() { Some(packaged) } else {
        dir.ancestors().find(|d| d.join("desktop/Cargo.toml").is_file()).map(|d| d.join("dist/cli/index.js"))
    };
    match script {
        Some(s) if s.is_file() => Ok((node, s)),
        Some(_) => Err("The agent isn't built yet. Run \"npm install\" and \"npm run build\" in the keycode folder, then try again.".into()),
        None => Err("KeyCode's agent files are missing. Reinstall KeyCode.".into()),
    }
}
