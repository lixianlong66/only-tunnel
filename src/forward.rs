use super::*;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Forward {
    pub meta: Arc<Mutex<Value>>,
    stop: Arc<AtomicBool>,
}
impl Drop for Forward {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release)
    }
}
pub fn open(app: &App, h: &Value, a: &Value) -> Result<Value> {
    let local = u16::try_from(a["local"].as_u64().unwrap_or(0))?;
    let port = u16::try_from(a["port"].as_u64().context("需要目标端口")?)?;
    ensure!(port != 0, "目标端口无效");
    let address = arg(a, "address")?.to_string();
    let listener = TcpListener::bind(("127.0.0.1", local))?;
    listener.set_nonblocking(true)?;
    let id = uid();
    let v = json!({"id":id,"host":h["id"],"label":h["label"],"address":address,"port":port,"local":listener.local_addr()?.port()});
    let meta = Arc::new(Mutex::new(v.clone()));
    let stop = Arc::new(AtomicBool::new(false));
    let host = h.clone();
    let mut initial = Some(remote::login(h)?);
    app.forwards.lock().unwrap().insert(
        id,
        Forward {
            meta: meta.clone(),
            stop: stop.clone(),
        },
    );
    thread::spawn(move || {
        while !stop.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((tcp, _)) => {
                    let stop = stop.clone();
                    let meta = meta.clone();
                    let host = host.clone();
                    let address = address.clone();
                    let first = initial.take();
                    thread::spawn(move || {
                        let result = first
                            .map_or_else(|| remote::login(&host), Ok)
                            .and_then(|s| relay(tcp, s, &address, port, &stop));
                        if let Err(e) = result {
                            meta.lock().unwrap()["error"] = json!(e.to_string())
                        }
                    });
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(40))
                }
                Err(e) => {
                    meta.lock().unwrap()["error"] = json!(e.to_string());
                    break;
                }
            }
        }
    });
    Ok(v)
}
fn relay(
    mut tcp: TcpStream,
    s: ssh2::Session,
    address: &str,
    port: u16,
    stop: &AtomicBool,
) -> Result<()> {
    let mut ch = s.channel_direct_tcpip(address, port, None)?;
    tcp.set_nonblocking(true)?;
    s.set_blocking(false);
    let mut buf = [0; 32768];
    let mut sent_eof = false;
    while !stop.load(Ordering::Acquire) {
        let mut idle = true;
        if !sent_eof {
            match tcp.read(&mut buf) {
                Ok(0) => {
                    s.set_blocking(true);
                    ch.send_eof()?;
                    s.set_blocking(false);
                    sent_eof = true
                }
                Ok(n) => {
                    s.set_blocking(true);
                    ch.write_all(&buf[..n])?;
                    s.set_blocking(false);
                    idle = false
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => (),
                Err(e) => return Err(e.into()),
            }
        }
        match ch.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                tcp.set_nonblocking(false)?;
                tcp.set_write_timeout(Some(Duration::from_secs(15)))?;
                tcp.write_all(&buf[..n])?;
                tcp.set_nonblocking(true)?;
                idle = false
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => (),
            Err(e) => return Err(e.into()),
        }
        if idle {
            thread::sleep(Duration::from_millis(5))
        }
    }
    Ok(())
}
