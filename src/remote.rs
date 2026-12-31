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
    sftp: Mutex<Sftp>,
    identity: Value,
}
fn slash(p: &Path) -> Result<String> {
    Ok(p.to_str()
        .context("不支持非 UTF-8 路径")?
        .replace('\\', "/"))
}
fn identity(h: &Value) -> Value {
    json!([h["address"], h["port"], h["user"], h["fingerprint"]])
}
fn saved_host(app: &App, id: &Value, expected: &Value) -> Result<Value> {
    let vault = app.vault.lock().unwrap();
    let h = vault["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["id"] == *id)
        .context("主机已删除")?;
    ensure!(
        identity(h) == *expected,
        "主机连接信息已变化，请重新打开主机"
    );
    Ok(h.clone())
}
impl Pane {
    fn connect(&self, app: &App) -> Result<Sftp> {
        let host = self.meta.lock().unwrap()["host"].clone();
        Ok(login(&saved_host(app, &host, &self.identity)?)?.sftp()?)
    }
}
fn list(p: &Pane, s: &Sftp, path: &Path) -> Result<Value> {
    // Some Windows SFTP servers return //dir. Do not let Path::join interpret it as a UNC share.
    let canonical = slash(&s.realpath(path)?)?;
    let real = PathBuf::from(if canonical.starts_with("//") {
        format!("/{}", canonical.trim_start_matches('/'))
    } else {
        canonical
    });
    let mut rows = vec![];
    for (file, info) in s.readdir(&real)? {
        let name = file
            .file_name()
            .and_then(|v| v.to_str())
            .context("无效文件名")?;
        rows.push(json!({"name":name,"path":slash(&file)?,"dir":info.is_dir(),"link":info.file_type().is_symlink(),"size":info.size,"mtime":info.mtime,"mode":info.perm.map(|v|format!("{:03o}",v&0o7777))}));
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
        sftp: Mutex::new(login(h)?.sftp()?),
        identity: identity(h),
    });
    let v = list(
        &p,
        &p.sftp.lock().unwrap(),
        Path::new(a["path"].as_str().unwrap_or(".")),
    )?;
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
fn chmod(s: &Sftp, path: &Path, perm: u32) -> Result<()> {
    s.setstat(
        path,
        ssh2::FileStat {
            perm: Some(perm),
            size: None,
            uid: None,
            gid: None,
            atime: None,
            mtime: None,
        },
    )?;
    Ok(())
}

fn existing(s: &Sftp, path: &Path) -> Result<Option<ssh2::FileStat>> {
    match s.lstat(path) {
        Ok(info) => Ok(Some(info)),
        Err(e) if matches!(e.code(), ssh2::ErrorCode::SFTP(2 | 10)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn upload_file(
    s: &Sftp,
    dest: &Path,
    policy: &str,
    mut pump: impl FnMut(&mut dyn Write) -> Result<u64>,
) -> Result<Value> {
    ensure!(
        matches!(policy, "fail" | "ask" | "duplicate" | "replace"),
        "未知重名处理方式"
    );
    let mut output = dest.to_owned();
    let stem = dest
        .file_stem()
        .and_then(|v| v.to_str())
        .context("文件名无效")?;
    let ext = dest
        .extension()
        .and_then(|v| v.to_str())
        .map(|v| format!(".{v}"))
        .unwrap_or_default();
    for index in 1..=1000 {
        match create(s, &output) {
            Ok(mut file) => {
                let n = pump(&mut file)?;
                file.close()?;
                return Ok(json!({"bytes":n,"dest":slash(&output)?}));
            }
            Err(error) => {
                let Some(info) = existing(s, &output)? else {
                    return Err(error);
                };
                match policy {
                    "ask" => return Ok(json!({"conflict":true,"replaceable":info.is_file()})),
                    "duplicate" => output = dest.with_file_name(format!("{stem} ({index}){ext}")),
                    "replace" => {
                        ensure!(info.is_file(), "只能替换普通文件");
                        let temp = dest.with_file_name(format!(".only-tunnel-{}.part", uid()));
                        let mut file = create(s, &temp)?;
                        let result = (|| -> Result<Value> {
                            let n = pump(&mut file)?;
                            file.close()?;
                            if let Some(mode) = info.perm {
                                chmod(s, &temp, mode & 0o777)?;
                            }
                            let current = s.lstat(dest)?;
                            ensure!(
                                current.is_file()
                                    && current.size == info.size
                                    && current.mtime == info.mtime,
                                "上传期间目标已变化，未替换"
                            );
                            // SFTP v3 servers may reject renaming over an existing file.
                            let backup = dest.with_file_name(format!(".only-tunnel-{}.bak", uid()));
                            let exclusive = Some(ssh2::RenameFlags::empty());
                            s.rename(dest, &backup, exclusive)?;
                            if let Err(e) = s.rename(&temp, dest, exclusive) {
                                s.rename(&backup, dest, exclusive).with_context(|| {
                                    format!("替换未完成，请核查原文件备份 {}", backup.display())
                                })?;
                                return Err(e.into());
                            }
                            s.unlink(&backup).with_context(|| {
                                format!("已替换，请手动清理备份 {}", backup.display())
                            })?;
                            Ok(json!({"bytes":n,"dest":slash(dest)?}))
                        })();
                        if result.is_err() {
                            let _ = s.unlink(&temp);
                        }
                        return result;
                    }
                    _ => bail!("目标已存在，未覆盖"),
                }
            }
        }
    }
    bail!("同名文件过多，请重新命名")
}

// Snapshot the tree before creating any destination, including on the same host.
fn copy_tree(
    src: &Sftp,
    dst: &Sftp,
    path: &Path,
    dest: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<u64> {
    let mut dirs = vec![(path.to_owned(), dest.to_owned())];
    let mut files = Vec::new();
    let mut total = 0u64;
    let mut i = 0;
    while i < dirs.len() {
        let (from, to) = dirs[i].clone();
        i += 1;
        for (entry, stat) in src.readdir(&from)? {
            let leaf = entry
                .file_name()
                .and_then(|v| v.to_str())
                .context("文件名无效")?;
            ensure!(
                from.join(leaf) == entry && !leaf.contains([':', '/', char::from(92)]),
                "目录项路径无效"
            );
            let out = to.join(leaf);
            if stat.is_dir() {
                dirs.push((entry, out));
            } else {
                ensure!(stat.is_file(), "不复制链接或特殊文件 {}", entry.display());
                total = total
                    .checked_add(stat.size.context("无法读取大小")?)
                    .context("目录过大")?;
                files.push((entry, out));
            }
            ensure!(dirs.len() + files.len() <= 100000, "目录超过十万项");
        }
    }
    progress(0, total);
    for (_, to) in dirs {
        dst.mkdir(&to, 0o755)?;
    }
    let mut done = 0;
    let mut buf = vec![0; 128 * 1024];
    for (from, to) in files {
        let mut input = src.open(&from)?;
        let mut output = create(dst, &to)?;
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            output.write_all(&buf[..n])?;
            done += n as u64;
            progress(done, total);
        }
        output.close()?;
    }
    ensure!(done == total, "源文件大小已变化，请核对复制结果");
    Ok(done)
}
// Transfer connections never hold a directory channel or registry lock during I/O.
fn transfer(app: &App, source: &Pane, target: &Pane, name: &str, a: &Value) -> Result<Value> {
    let path = Path::new(arg(a, "path")?);
    let dest = Path::new(arg(a, "dest")?);
    let key = uid();
    let upload = name == "sftp.upload";
    let download = name == "sftp.download";
    let file = path
        .file_name()
        .and_then(|s| s.to_str())
        .context("无效文件名")?;
    let mut status = json!({"id":key,"pane":a["id"],"target":a["target"],"name":file,"tool":name,"bytes":0,"total":null});
    let report = |v: &Value| {
        app.transfers.lock().unwrap().insert(key.clone(), v.clone());
    };
    report(&status);
    let result = (|| -> Result<Value> {
        let s = source.connect(app)?;
        if name == "sftp.copy" && s.lstat(path)?.is_dir() {
            let dst = target.connect(app)?;
            let bytes = copy_tree(&s, &dst, path, dest, |done, total| {
                status["bytes"] = json!(done);
                status["total"] = json!(total);
                report(&status);
            })?;
            return Ok(json!({"bytes":bytes}));
        }
        let (mut input, total): (Box<dyn Read>, Option<u64>) = if upload {
            let f = fs::File::open(path)?;
            ensure!(f.metadata()?.is_file(), "请拖入普通文件");
            let n = f.metadata()?.len();
            (Box::new(f), Some(n))
        } else {
            let n = s.stat(path)?.size;
            (Box::new(s.open(path)?), n)
        };
        status["total"] = json!(total);
        report(&status);
        let mut pump = |out: &mut dyn Write| -> Result<u64> {
            let mut buf = vec![0; 128 * 1024];
            let mut done = 0u64;
            loop {
                let n = input.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                done += n as u64;
                status["bytes"] = json!(done);
                report(&status);
            }
            ensure!(
                total.is_none_or(|len| len == done),
                "源文件大小变化或传输不完整"
            );
            Ok(done)
        };
        let bytes = if download {
            let mut out = fs::File::create_new(dest)?;
            let n = pump(&mut out)?;
            out.sync_all()?;
            n
        } else {
            if upload {
                return upload_file(&s, dest, a["conflict"].as_str().unwrap_or("fail"), pump);
            }
            let other = target.connect(app)?;
            let mut out = create(&other, dest)?;
            let n = pump(&mut out)?;
            out.close()?;
            n
        };
        Ok(json!({"bytes":bytes}))
    })();
    app.transfers.lock().unwrap().remove(&key);
    if !download {
        target.meta.lock().unwrap()["rev"] = json!(uid());
    }
    result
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
    if name == "sftp.close" {
        app.panes.lock().unwrap().remove(arg(a, "id")?);
        for t in app.terms.lock().unwrap().values_mut() {
            if t.meta["pane"] == a["id"] {
                t.meta["pane"] = Value::Null;
            }
        }
        return Ok(json!(true));
    }
    if matches!(name, "sftp.upload" | "sftp.download" | "sftp.copy") {
        let target = if name == "sftp.copy" {
            get("target")?
        } else {
            p.clone()
        };
        return transfer(app, &p, &target, name, a);
    }
    // A view refresh can race a save or another refresh. Queue on this pane only.
    let mut channel = p
        .sftp
        .lock()
        .map_err(|_| anyhow!("连接异常，请重新打开面板"))?;
    ensure!(
        app.panes.lock().unwrap().contains_key(arg(a, "id")?),
        "SFTP 已关闭"
    );
    if name == "sftp.reconnect" {
        let meta = p.meta.lock().unwrap().clone();
        let path = Path::new(a["path"].as_str().unwrap_or(arg(&meta, "path")?));
        *channel = p.connect(app)?;
        return list(&p, &channel, path);
    }
    let path = Path::new(arg(a, "path")?);
    if name == "sftp.list" {
        // Retry only directory reads on a broken transport. Never replay writes.
        return match list(&p, &channel, path) {
            Err(e)
                if matches!(
                    e.downcast_ref::<ssh2::Error>().map(|e| e.code()),
                    Some(ssh2::ErrorCode::Session(_) | ssh2::ErrorCode::SFTP(6 | 7))
                ) =>
            {
                *channel = p.connect(app)?;
                list(&p, &channel, path)
            }
            result => result,
        };
    }
    let s = &*channel;
    if name.starts_with("archive.") {
        let result = archive::handle(s, name, a, path)?;
        if name == "archive.save" {
            p.meta.lock().unwrap()["rev"] = json!(uid());
        }
        return Ok(result);
    }
    let dest = || arg(a, "dest").map(Path::new);
    match name {
        "sftp.chmod" => {
            let mode = arg(a, "mode")?;
            ensure!(
                (3..=4).contains(&mode.len()) && mode.bytes().all(|c| matches!(c, b'0'..=b'7')),
                "请输入三至四位八进制权限"
            );
            ensure!(
                !s.lstat(path)?.file_type().is_symlink(),
                "不修改符号链接权限"
            );
            chmod(s, path, u32::from_str_radix(mode, 8)?)?;
        }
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
        "sftp.preview" => {
            let mut buf = Vec::new();
            s.open(path)?.take(4097).read_to_end(&mut buf)?;
            let truncated = buf.len() > 4096;
            buf.truncate(4096);
            let hex = buf
                .chunks(16)
                .enumerate()
                .map(|(i, row)| {
                    let bytes = row
                        .iter()
                        .map(|b| format!("{b:02X}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let text: String = row
                        .iter()
                        .map(|b| {
                            if b.is_ascii_graphic() {
                                *b as char
                            } else {
                                '.'
                            }
                        })
                        .collect();
                    format!("{:08X}  {bytes:47}  {text}", i * 16)
                })
                .collect::<Vec<_>>()
                .join("\n");
            return Ok(json!({"hex":hex,"truncated":truncated}));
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
    identity: Value,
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
pub fn shell(app: &App, h: &Value, resume: Option<(&str, Value)>) -> Result<Value> {
    let s = login(h)?;
    let mut c = s.channel_session()?;
    c.request_pty("xterm-256color", None, Some((100, 30, 0, 0)))?;
    c.shell()?;
    s.set_blocking(false);
    let (tx, rx) = mpsc::channel();
    let (meta, output) = {
        let mut terms = app.terms.lock().unwrap();
        if let Some((id, previous)) = resume {
            let t = terms.get_mut(id).context("终端已关闭")?;
            let mut o = t.output.lock().unwrap();
            ensure!(
                o.end.is_some() && t.meta["generation"] == previous,
                "终端已重新连接"
            );
            o.end = None;
            o.bytes
                .extend_from_slice(b"\r\n\x1b[0m--- SSH reconnected ---\r\n");
            t.tx = tx;
            t.meta["generation"] = json!(uid());
            (t.meta.clone(), t.output.clone())
        } else {
            let id = uid();
            let meta = json!({"id":id,"label":h["label"],"host":h["id"],"generation":uid()});
            let output = Arc::new(Mutex::new(Output::default()));
            terms.insert(
                id,
                Terminal {
                    meta: meta.clone(),
                    identity: identity(h),
                    tx,
                    output: output.clone(),
                },
            );
            (meta, output)
        }
    };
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
        "terminal.reconnect" => {
            ensure!(t.output.lock().unwrap().end.is_some(), "终端尚未断开");
            let host = t.meta["host"].clone();
            let previous = t.meta["generation"].clone();
            let expected = t.identity.clone();
            drop(terms);
            return shell(
                app,
                &saved_host(app, &host, &expected)?,
                Some((id, previous)),
            );
        }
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
