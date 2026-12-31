#![windows_subsystem = "windows"]
mod archive;
mod forward;
const TEXT_LIMIT: usize = 32 * 1024 * 1024;
fn revision(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}
mod remote;
mod vault;
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows},
    window::{Icon, ResizeDirection, WindowBuilder},
};
use tiny_http::{Header, Response, Server};
fn uid() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
fn arg<'a>(a: &'a Value, k: &str) -> Result<&'a str> {
    a[k].as_str()
        .filter(|v| !v.is_empty())
        .with_context(|| format!("缺少 {k}"))
}
struct App {
    dir: PathBuf,
    vault: Mutex<Value>,
    transfers: Mutex<HashMap<String, Value>>,
    panes: Mutex<HashMap<String, Arc<remote::Pane>>>,
    terms: Mutex<HashMap<String, remote::Terminal>>,
    view: Mutex<Value>,
    forwards: Mutex<HashMap<String, forward::Forward>>,
    endpoint: String,
}
fn tools() -> Value {
    json!({
    "app.state":"查看主机、片段、面板、终端、传输进度 transfers 和当前视图",
    "app.view":"切换页面 · page=hosts|sftp|terminal|snippets|forward|agent, id? 终端 ID, pane? 同主机右侧面板 ID，null 收起",
    "group.create":"新建分组 · label",
    "group.rename":"重命名分组 · label, newLabel",
    "group.delete":"移除分组并保留主机 · label, confirm=true",
    "host.probe":"获取待核对的主机指纹 · address, port?=22",
    "host.save":"新增或更新 · id?, label, address, user, port?, group?, fingerprint, key? 本地私钥路径, secret? 密码或口令",
    "host.delete":"删除主机 · id, confirm=true",
    "snippet.save":"保存命令 · id?, label, command",
    "snippet.delete":"删除片段 · id, confirm=true",
    "forward.open":"本地端口转发 · host 主机 ID, local? 本机端口（默认自动分配）, address 目标地址, port 目标端口",
    "forward.close":"关闭转发 · id",
    "appearance.get":"读取终端外观、默认值、字体和主题列表",
    "appearance.set":"即时应用并保存 · fontFamily?, fontSize? 9–40, lineHeight? 1–2, cursorStyle? block|bar|underline, cursorBlink?, theme?, reset?=true 恢复默认",
    "terminal.reconnect":"原标签重连已断开的 SSH · id，可继续使用原 cursor",
    "terminal.open":"建立 SSH 终端 · host 主机 ID",
    "terminal.read":"增量读取 · id, cursor?=0，返回 text、base64 和下一 cursor",
    "terminal.write":"发送按键 · id, text，执行命令末尾加 \\r",
    "terminal.resize":"调整终端 · id, cols, rows",
    "terminal.close":"断开终端 · id",
    "sftp.reconnect":"重建面板连接并返回目录 · id, path? 默认当前目录",
    "sftp.open":"打开独立面板 · host 主机 ID, path? 默认主目录",
    "sftp.list":"切换目录并列出文件 · id, path",
    "sftp.mkdir":"新建目录 · id, path",
    "sftp.rename":"重命名 · id, path, dest",
    "sftp.read":"读取 UTF-8 文件 ≤ 32 MiB，返回 text 和 revision · id, path",
    "sftp.write":"写入文本 · id, path, text, overwrite?=false, expected? 原文, revision? 文件版本, returnRevision? 返回新版本",
    "archive.list":"浏览 ZIP/JAR/WAR/TAR/TGZ/TAR.GZ/GZ · id 面板, path 远端包路径",
    "archive.read":"读取包内文件 · id, path, entry 包内路径, revision? 包版本",
    "archive.save":"将修改另存为新包 · id, path, entry, text, revision 原包版本, dest 同目录新包绝对路径",
    "sftp.preview":"十六进制预览前 4 KiB · id, path",
    "sftp.chmod":"编辑文件或目录权限 · id, path, mode 三至四位八进制字符串",
    "sftp.upload":"上传 · id, path 本地文件, dest 远端文件，conflict? 默认拒绝，ask 返回冲突，duplicate 保留两份，replace 经确认后替换普通文件",
    "sftp.download":"下载 · id, path 远端文件, dest 本地文件",
    "sftp.copy":"跨面板复制文件或目录 · id, path, target 目标面板 ID, dest 目标文件",
    "sftp.delete":"删除文件或空目录 · id, path, confirm=true",
    "sftp.close":"关闭面板 · id"
    })
}
impl App {
    fn call(&self, n: &str, a: &Value) -> Result<Value> {
        ensure!(!tools()[n].is_null(), "未知工具 {n}");
        match n {
            "app.state" => {
                let mut v = vault::public(self.vault.lock().unwrap().clone());
                v["transfers"] = json!(self.transfers.lock().unwrap().values().collect::<Vec<_>>());
                v["panes"] = json!(
                    self.panes
                        .lock()
                        .unwrap()
                        .values()
                        .map(|p| p.meta.lock().unwrap().clone())
                        .collect::<Vec<_>>()
                );
                v["terms"] = json!(
                    self.terms
                        .lock()
                        .unwrap()
                        .values()
                        .map(|t| t.status())
                        .collect::<Vec<_>>()
                );
                v["forwards"] = json!(
                    self.forwards
                        .lock()
                        .unwrap()
                        .values()
                        .map(|f| f.meta.lock().unwrap().clone())
                        .collect::<Vec<_>>()
                );
                v["view"] = self.view.lock().unwrap().clone();
                Ok(v)
            }
            "appearance.get" => {
                let mut schema = vault::appearance_schema().clone();
                schema["current"] = self.vault.lock().unwrap()["appearance"].clone();
                Ok(schema)
            }
            "app.view" => {
                let page = arg(a, "page")?;
                ensure!(
                    ["hosts", "sftp", "terminal", "snippets", "forward", "agent"].contains(&page),
                    "无效页面"
                );
                if let Some(pane) = a.get("pane") {
                    ensure!(page == "terminal", "只有终端可以挂载右侧目录");
                    let id = arg(a, "id")?;
                    let mut terms = self.terms.lock().unwrap();
                    let t = terms.get_mut(id).context("终端已关闭")?;
                    if !pane.is_null() {
                        let panes = self.panes.lock().unwrap();
                        let p = panes.get(arg(a, "pane")?).context("面板已关闭")?;
                        ensure!(
                            p.meta.lock().unwrap()["host"] == t.meta["host"],
                            "主机不匹配"
                        );
                    }
                    t.meta["pane"] = pane.clone();
                }
                let v = json!({"page":page,"id":a["id"].as_str()});
                *self.view.lock().unwrap() = v.clone();
                Ok(v)
            }
            "host.probe" => Ok(json!({"fingerprint":remote::handshake(a)?.1})),
            "appearance.set" | "group.create" | "group.rename" | "group.delete" | "host.save"
            | "host.delete" | "snippet.save" | "snippet.delete" => vault::change(self, n, a),
            "forward.close" => {
                self.forwards
                    .lock()
                    .unwrap()
                    .remove(arg(a, "id")?)
                    .context("转发不存在")?;
                Ok(json!(true))
            }
            "terminal.open" | "sftp.open" | "forward.open" => {
                let id = arg(a, "host")?;
                let h = self.vault.lock().unwrap()["hosts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|h| h["id"] == id)
                    .cloned()
                    .context("主机不存在")?;
                if n == "forward.open" {
                    forward::open(self, &h, a)
                } else if n == "terminal.open" {
                    remote::shell(self, &h, None)
                } else {
                    remote::open(self, &h, a)
                }
            }
            _ if n.starts_with("sftp.") || n.starts_with("archive.") => remote::files(self, n, a),
            _ => remote::terminal(self, n, a),
        }
    }
    fn dispatch(&self, request: &Value, ui: bool) -> Value {
        let name = request["name"].as_str().unwrap_or("");
        let a = &request["arguments"];
        let result = match name {
            "info" if ui => Ok(
                json!({"url":self.endpoint,"tools":tools(),"session":self.dir.join("agent.json")}),
            ),
            // Clipboard access is local to the embedded UI, never an HTTP tool.
            "clipboard.read" if ui => clipboard_win::get_clipboard_string()
                .map(Value::String)
                .map_err(|_| anyhow!("剪贴板中没有可用文本或正在被占用")),
            "clipboard.write" if ui => arg(a, "text").and_then(|text| {
                clipboard_win::set_clipboard_string(text)
                    .map(|_| json!(true))
                    .map_err(|_| anyhow!("无法写入剪贴板，请重试"))
            }),
            "pick.upload" if ui => Ok(json!(rfd::FileDialog::new().pick_files())),
            "pick" if ui => {
                let dialog = rfd::FileDialog::new();
                let file = if let Some(filename) = a["save"].as_str() {
                    dialog.set_file_name(filename).save_file()
                } else {
                    dialog.pick_file()
                };
                Ok(json!(file))
            }
            _ => self.call(name, a),
        };
        match result {
            Ok(v) => json!({"ok":true,"result":v}),
            Err(e) => json!({"ok":false,"error":format!("{e:#}")}),
        }
    }
}
fn serve(server: Arc<Server>, app: Arc<App>, token: String) {
    let auth = format!("Bearer {token}");
    let host = app.endpoint.trim_start_matches("http://").to_string();
    for _ in 0..12 {
        let app = app.clone();
        let auth = auth.clone();
        let host = host.clone();
        let server = server.clone();
        thread::spawn(move || {
            for mut r in server.incoming_requests() {
                let header = |k: &'static str| {
                    r.headers()
                        .iter()
                        .find(|h| h.field.equiv(k))
                        .map(|h| h.value.as_str())
                };
                let (status, v) = if header("Host") != Some(host.as_str())
                    || header("Origin").is_some()
                    || header("Authorization") != Some(auth.as_str())
                {
                    (403, json!({"ok":false,"error":"Forbidden"}))
                } else if r.url() == "/v1/tools" && r.method() == &tiny_http::Method::Get {
                    (200, tools())
                } else if r.url() == "/v1/call"
                    && r.method() == &tiny_http::Method::Post
                    && r.body_length().is_some_and(|n| n <= 96 * 1024 * 1024)
                {
                    match serde_json::from_reader::<_, Value>(std::io::BufReader::new(
                        r.as_reader(),
                    )) {
                        Ok(v) => (200, app.dispatch(&v, false)),
                        Err(_) => (400, json!({"ok":false,"error":"Invalid JSON"})),
                    }
                } else {
                    (404, json!({"ok":false,"error":"Invalid route or length"}))
                };
                let _ = r.respond(
                    Response::from_string(v.to_string())
                        .with_status_code(status)
                        .with_header(
                            Header::from_bytes("Content-Type", "application/json; charset=utf-8")
                                .unwrap(),
                        )
                        .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap()),
                );
            }
        });
    }
}
fn agent_context(value: &Value) -> Result<Value> {
    let host = arg(value, "host")?;
    ensure!(
        host.len() == 32 && host.bytes().all(|b| b.is_ascii_hexdigit()),
        "主机 ID 格式异常"
    );
    Ok(json!({"type":"ssh-host","host":host}))
}
#[test]
fn only_agent_sends_host_reference() {
    let host = uid();
    let data=agent_context(&json!({"host":host,"secret":"example","address":"192.0.2.1","label":"local","terminal":"example"})).unwrap();
    assert_eq!(data, json!({"type":"ssh-host","host":host}));
    assert!(agent_context(&json!({"host":"not-an-id"})).is_err());
}
fn launch() -> Result<()> {
    let dir =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA")?).join("OnlyTunnel");
    fs::create_dir_all(&dir)?;
    let _lock = std::os::windows::fs::OpenOptionsExt::share_mode(
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false),
        0,
    )
    .open(dir.join("instance.lock"))
    .context("Only Tunnel 已运行或数据目录不可写")?;
    let server = Arc::new(Server::http("127.0.0.1:0").map_err(|e| anyhow!("{e}"))?);
    let endpoint = format!("http://{}", server.server_addr());
    let token = uid() + &uid();
    let app = Arc::new(App {
        vault: Mutex::new(vault::load(&dir)?),
        dir: dir.clone(),
        endpoint: endpoint.clone(),
        view: Mutex::new(json!({"page":"hosts"})),
        terms: Mutex::default(),
        transfers: Mutex::default(),
        panes: Mutex::default(),
        forwards: Mutex::default(),
    });
    serve(server, app.clone(), token.clone());
    let session = dir.join("agent.json");
    fs::write(&session, json!({"url":endpoint,"token":token}).to_string())?;
    if std::env::args().any(|a| a == "--headless") {
        loop {
            thread::park()
        }
    }
    enum UiEvent {
        Script(String),
        LoadEditor,
        Window(String),
    }
    let events = EventLoopBuilder::<UiEvent>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Only Tunnel")
        .with_decorations(false)
        .with_inner_size(LogicalSize::new(1360., 860.))
        .with_min_inner_size(LogicalSize::new(950., 610.))
        .with_window_icon(Some(Icon::from_resource(1, Some((32, 32).into()))?))
        .with_taskbar_icon(Some(Icon::from_resource(1, Some((64, 64).into()))?))
        .build(&events)?;
    let proxy = events.create_proxy();
    let agent = only_agent_sdk::OnlyAgent::new("only-tunnel")?
        .skill("only-tunnel")
        .context(agent_context);
    use wry::{DragDropEvent, WebViewBuilderExtWindows};
    let drag_proxy = proxy.clone();
    let web = wry::WebViewBuilder::new()
        .with_default_context_menus(false)
        .with_drag_drop_handler(move |event| {
            let data = match event {
                DragDropEvent::Enter { position, .. } | DragDropEvent::Over { position } => {
                    json!({"position":position})
                }
                DragDropEvent::Drop { position, paths } => {
                    json!({"position":position,"paths":paths})
                }
                _ => Value::Null,
            };
            let _ = drag_proxy.send_event(UiEvent::Script(format!("window.sftpDrop?.({data})")));
            true
        })
        .with_initialization_script(only_agent_sdk::SCRIPT)
        .with_html(include_str!("../ui/index.html"))
        .with_devtools(false)
        .with_navigation_handler({
            let initial = std::cell::Cell::new(true);
            move |url| {
                url == "about:blank"
                    || (initial.replace(false) && url.starts_with("data:text/html"))
            }
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            if let Ok(v) = serde_json::from_str::<Value>(req.body()) {
                let reply = proxy.clone();
                if agent.handle(&v, move |js| {
                    let _ = reply.send_event(UiEvent::Script(js));
                }) {
                    return;
                }
                if v["name"] == "editor.load" {
                    let _ = proxy.send_event(UiEvent::LoadEditor);
                    return;
                }
                if let Some(action) = v["window"].as_str() {
                    let _ = proxy.send_event(UiEvent::Window(action.to_owned()));
                    return;
                }
                let proxy = proxy.clone();
                let app = app.clone();
                thread::spawn(move || {
                    let result = app.dispatch(&v, true);
                    let _ = proxy.send_event(UiEvent::Script(format!(
                        "window.reply({},{})",
                        v["seq"].as_u64().unwrap_or(0),
                        result
                    )));
                });
            }
        })
        .build(&window)?;
    events.run(move |event, _, control| {
        *control = ControlFlow::Wait;
        match event {
            Event::UserEvent(UiEvent::Window(action)) => match action.as_str() {
                "minimize" => window.set_minimized(true),
                "maximize" => window.set_maximized(!window.is_maximized()),
                "close" => {
                    let _ = fs::remove_file(&session);
                    *control = ControlFlow::Exit;
                }
                "drag" => {
                    let _ = window.drag_window();
                }
                edge if !window.is_maximized() => {
                    use ResizeDirection::*;
                    let dir = match edge {
                        "n" => North,
                        "s" => South,
                        "e" => East,
                        "w" => West,
                        "ne" => NorthEast,
                        "nw" => NorthWest,
                        "se" => SouthEast,
                        "sw" => SouthWest,
                        _ => return,
                    };
                    let _ = window.drag_resize_window(dir);
                }
                _ => (),
            },
            Event::UserEvent(UiEvent::LoadEditor) => {
                let _ = web.evaluate_script(include_str!("../ui/editor.bundle.js"));
            }
            Event::UserEvent(UiEvent::Script(js)) => {
                let _ = web.evaluate_script(&js);
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                let _ = fs::remove_file(&session);
                *control = ControlFlow::Exit
            }
            _ => (),
        }
    })
}
fn main() {
    if let Err(e) = launch() {
        rfd::MessageDialog::new()
            .set_title("Only Tunnel")
            .set_description(format!("{e:#}"))
            .show();
    }
}
