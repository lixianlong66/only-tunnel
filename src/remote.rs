use super::*;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use ssh2::{OpenFlags, OpenType, Session, Sftp};
use std::{
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    sync::mpsc,
};

pub fn handshake(h: &Value) -> Result<(Session, String)> {
    let port = h["port"].as_u64().unwrap_or(22);
    ensure!((1..=65535).contains(&port), "端口无效");
    let mut tcp = None;
    for addr in (arg(h, "address")?, port as u16).to_socket_addrs()?.take(4) {
        if let Ok(t) = TcpStream::connect_timeout(&addr, Duration::from_secs(6)) {
            tcp = Some(t);
            break;
        }
    }
    let mut s = Session::new()?;
    s.set_tcp_stream(tcp.context("无法连接，请检查地址和端口")?);
    s.set_timeout(15000);
    s.handshake()?;
    let fp = format!(
        "SHA256:{}",
        STANDARD_NO_PAD.encode(
            s.host_key_hash(ssh2::HashType::Sha256)
                .context("无法读取主机指纹")?
        )
    );
    Ok((s, fp))
}
pub fn login(h: &Value) -> Result<Session> {
    let (s, fp) = handshake(h)?;
    ensure!(
        h["fingerprint"] == fp,
        "主机密钥不匹配，已停止认证。当前指纹 {fp}"
    );
    let user = arg(h, "user")?;
    let pass = h["secret"].as_str().unwrap_or("");
    if let Ok(key) = arg(h, "key") {
        s.userauth_pubkey_file(
            user,
            None,
            Path::new(key),
            (!pass.is_empty()).then_some(pass),
        )?;
    } else {
        s.userauth_password(user, pass)?
    }
    ensure!(s.authenticated(), "认证失败");
    Ok(s)
}

pub struct Pane {
    pub meta: Mutex<Value>,
    pub sftp: Sftp,
    pub busy: Mutex<()>,
}
fn slash(p: &Path) -> Result<String> {
    Ok(p.to_str()
        .context("不支持非 UTF-8 路径")?
        .replace('\\', "/"))
}
fn list(p: &Pane, path: &Path) -> Result<Value> {
    // Some Windows SFTP servers return //dir. Do not let Path::join interpret it as a UNC share.
    let canonical = slash(&p.sftp.realpath(path)?)?;
    let real = PathBuf::from(if canonical.starts_with("//") {
        format!("/{}", canonical.trim_start_matches('/'))
    } else {
        canonical
    });
    let mut rows = vec![];
    for (file, info) in p.sftp.readdir(&real)? {
        let name = file
            .file_name()
            .and_then(|v| v.to_str())
            .context("无效文件名")?;
        rows.push(json!({"name":name,"path":slash(&file)?,"dir":info.is_dir(),"link":info.file_type().is_symlink(),"size":info.size,"mtime":info.mtime}));
    }
    rows.sort_by(|x, y| {
        y["dir"]
            .as_bool()
            .cmp(&x["dir"].as_bool())
            .then(x["name"].as_str().cmp(&y["name"].as_str()))
    });
    let path = slash(&real)?;
    let mut meta = p.meta.lock().unwrap();
    meta["path"] = json!(path);
    Ok(json!({"path":path,"files":rows,"rev":meta["rev"],"id":meta["id"]}))
}
pub fn open(app: &App, h: &Value, a: &Value) -> Result<Value> {
    let id = uid();
    let p = Arc::new(Pane {
        meta: Mutex::new(json!({"id":id,"host":h["id"],"label":h["label"],"path":".","rev":null})),
        sftp: login(h)?.sftp()?,
        busy: Mutex::new(()),
    });
    let v = list(&p, Path::new(a["path"].as_str().unwrap_or(".")))?;
    app.panes.lock().unwrap().insert(id, p);
    Ok(v)
}
pub(crate) fn create(s: &Sftp, path: &Path) -> Result<ssh2::File> {
    Ok(s.open_mode(
        path,
        OpenFlags::WRITE | OpenFlags::EXCLUSIVE,
        0o600,
        OpenType::File,
    )?)
}
fn read_text(s: &Sftp, path: &Path) -> Result<Vec<u8>> {
    let f = s.open(path)?;
    ensure!(
        s.stat(path)?.size.unwrap_or(0) <= TEXT_LIMIT as u64,
        "超过 32 MiB，请下载查看"
    );
    let mut bytes = Vec::new();
    f.take((TEXT_LIMIT + 1) as u64).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= TEXT_LIMIT, "超过 32 MiB，请下载查看");
    Ok(bytes)
}
pub fn files(app: &App, name: &str, a: &Value) -> Result<Value> {
    let get = |k| -> Result<Arc<Pane>> {
        let id = arg(a, k)?;
        app.panes
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .context("SFTP 已关闭")
    };
    let p = get("id")?;
    let _guard = p
        .busy
        .try_lock()
        .map_err(|_| anyhow!("面板正忙，请稍后重试"))?;
    let s = &p.sftp;
    if name == "sftp.close" {
        app.panes.lock().unwrap().remove(arg(a, "id")?);
        for t in app.terms.lock().unwrap().values_mut() {
            if t.meta["pane"] == a["id"] {
                t.meta["pane"] = Value::Null;
            }
        }
        return Ok(json!(true));
    }
    let path = Path::new(arg(a, "path")?);
    if name.starts_with("archive.") {
        let result = archive::handle(s, name, a, path)?;
        if name == "archive.save" {
            p.meta.lock().unwrap()["rev"] = json!(uid());
        }
        return Ok(result);
    }
    let dest = || arg(a, "dest").map(Path::new);
    match name {
        "sftp.list" => return list(&p, path),
        "sftp.mkdir" => s.mkdir(path, 0o755)?,
        "sftp.rename" => s.rename(path, dest()?, Some(ssh2::RenameFlags::empty()))?,
        "sftp.delete" => {
            ensure!(a["confirm"] == true, "需要确认");
            if s.lstat(path)?.is_dir() {
                s.rmdir(path)?
            } else {
                s.unlink(path)?
            }
        }
        "sftp.read" => {
            let bytes = read_text(s, path)?;
            let rev = revision(&bytes);
            return Ok(json!({"text":String::from_utf8(bytes)?,"revision":rev}));
        }
        "sftp.write" => {
            let text = a["text"].as_str().context("缺少 text")?;
            ensure!(text.len() <= TEXT_LIMIT, "超过 32 MiB，请使用文件上传");
            let mut f = if a["overwrite"] == true {
                // Compare under the pane lock before truncating a file opened in the UI.
                if a.get("expected").is_some() || a.get("revision").is_some() {
                    let current = read_text(s, path)?;
                    ensure!(
                        a.get("expected")
                            .is_none_or(|v| v.as_str().is_some_and(|s| current == s.as_bytes()))
                            && a.get("revision")
                                .is_none_or(|v| v.as_str() == Some(revision(&current).as_str())),
                        "远端文件已变化，未覆盖。请复制保留修改后重新打开文件。"
                    );
                }
                s.create(path)?
            } else {
                create(s, path)?
            };
            f.write_all(text.as_bytes())?;
            f.close()?;
            p.meta.lock().unwrap()["rev"] = json!(uid());
            return Ok(if a["returnRevision"] == true {
                json!({"revision":revision(text.as_bytes())})
            } else {
                json!(true)
            });
        }
        "sftp.download" => {
            let mut input = s.open(path)?;
            let mut out = fs::File::create_new(dest()?)?;
            let n = io::copy(&mut input, &mut out)?;
            out.sync_all()?;
            return Ok(json!({"bytes":n}));
        }
        "sftp.upload" | "sftp.copy" => {
            let other = if name == "sftp.copy" {
                Some(get("target")?)
            } else {
                None
            };
            let _target = other
                .as_ref()
                .filter(|q| !Arc::ptr_eq(&p, q))
                .map(|q| q.busy.try_lock().map_err(|_| anyhow!("目标面板正忙")))
                .transpose()?;
            let mut input: Box<dyn Read> = if other.is_some() {
                Box::new(s.open(path)?)
            } else {
                Box::new(fs::File::open(path)?)
            };
            let mut out = create(other.as_ref().map_or(s, |q| &q.sftp), dest()?)?;
            let n = io::copy(&mut input, &mut out)?;
            out.close()?;
            other.as_ref().unwrap_or(&p).meta.lock().unwrap()["rev"] = json!(uid());
            return Ok(json!({"bytes":n}));
        }
        _ => bail!("未知 SFTP 工具"),
    };
    p.meta.lock().unwrap()["rev"] = json!(uid());
    Ok(json!(true))
}

#[derive(Default)]
struct Output {
    bytes: Vec<u8>,
    base: u64,
    end: Option<String>,
}
enum Input {
    Write(Vec<u8>),
    Resize(u32, u32),
}
pub struct Terminal {
    pub meta: Value,
    tx: mpsc::Sender<Input>,
    output: Arc<Mutex<Output>>,
}
impl Terminal {
    pub fn status(&self) -> Value {
        let mut meta = self.meta.clone();
        meta["end"] = json!(self.output.lock().unwrap().end);
        meta
    }
}
pub fn shell(app: &App, h: &Value) -> Result<Value> {
    let s = login(h)?;
    let mut c = s.channel_session()?;
    c.request_pty("xterm-256color", None, Some((100, 30, 0, 0)))?;
    c.shell()?;
    s.set_blocking(false);
    let id = uid();
    let meta = json!({"id":id,"label":h["label"],"host":h["id"]});
    let (tx, rx) = mpsc::channel();
    let output = Arc::new(Mutex::new(Output::default()));
    app.terms.lock().unwrap().insert(
        id,
        Terminal {
            meta: meta.clone(),
            tx,
            output: output.clone(),
        },
    );
    thread::spawn(move || {
        let run = || -> Result<()> {
            let mut buf = [0; 32768];
            loop {
                match rx.try_recv() {
                    Ok(input) => {
                        s.set_blocking(true);
                        match input {
                            Input::Write(data) => c.write_all(&data)?,
                            Input::Resize(w, h) => c.request_pty_size(w, h, None, None)?,
                        }
                        s.set_blocking(false)
                    }
                    Err(mpsc::TryRecvError::Disconnected) => break,
                    _ => (),
                }
                match c.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let mut o = output.lock().unwrap();
                        o.bytes.extend_from_slice(&buf[..n]);
                        if o.bytes.len() > 2097152 {
                            o.bytes.drain(..524288);
                            o.base += 524288;
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(12))
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            Ok(())
        };
        let mut run = run;
        let end = run().err().map_or("连接结束".into(), |e| e.to_string());
        output.lock().unwrap().end = Some(end);
    });
    Ok(meta)
}
pub fn terminal(app: &App, name: &str, a: &Value) -> Result<Value> {
    let id = arg(a, "id")?;
    let mut terms = app.terms.lock().unwrap();
    let t = terms.get(id).context("终端不存在")?;
    match name {
        "terminal.read" => {
            let o = t.output.lock().unwrap();
            let cursor = a["cursor"].as_u64().unwrap_or(0);
            let start = (cursor.saturating_sub(o.base) as usize).min(o.bytes.len());
            let data = &o.bytes[start..(start + 65536).min(o.bytes.len())];
            return Ok(
                json!({"cursor":o.base+(start+data.len()) as u64,"base64":STANDARD.encode(data),"text":String::from_utf8_lossy(data),"end":o.end,"truncated":cursor<o.base}),
            );
        }
        "terminal.write" => {
            t.tx.send(Input::Write(arg(a, "text")?.as_bytes().to_vec()))
                .map_err(|_| anyhow!("已断开"))?
        }
        "terminal.resize" => {
            t.tx.send(Input::Resize(
                a["cols"].as_u64().unwrap_or(100).clamp(2, 1000) as u32,
                a["rows"].as_u64().unwrap_or(30).clamp(2, 500) as u32,
            ))
            .map_err(|_| anyhow!("已断开"))?
        }
        "terminal.close" => {
            terms.remove(id);
        }
        _ => bail!("未知终端工具"),
    };
    Ok(json!(true))
}
