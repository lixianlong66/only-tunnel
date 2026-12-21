use super::*;
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

fn protect(data: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into()?,
        pbData: data.as_ptr() as _,
    };
    unsafe {
        let mut out = std::mem::zeroed();
        let ok = if encrypt {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                1,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                1,
                &mut out,
            )
        };
        ensure!(ok != 0, "DPAPI {}", std::io::Error::last_os_error());
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Ok(bytes)
    }
}
pub fn load(dir: &Path) -> Result<Value> {
    let p = dir.join("vault.dat");
    if !p.try_exists()? {
        return Ok(json!({"hosts":[],"snippets":[],"groups":[]}));
    }
    let mut v: Value = serde_json::from_slice(&protect(&fs::read(p)?, false)?)?;
    collect_groups(&mut v)?;
    Ok(v)
}
fn collect_groups(v: &mut Value) -> Result<()> {
    let names: Vec<_> = v["hosts"]
        .as_array_mut()
        .context("无效主机列表")?
        .iter_mut()
        .map(|h| {
            let label = json!(h["group"].as_str().unwrap_or("").trim());
            h["group"] = label.clone();
            label
        })
        .collect();
    if v["groups"].is_null() {
        v["groups"] = json!([])
    }
    let groups = v["groups"].as_array_mut().context("无效分组列表")?;
    for g in names {
        if g != "" && !groups.contains(&g) {
            groups.push(g)
        }
    }
    Ok(())
}
pub fn public(mut v: Value) -> Value {
    for h in v["hosts"].as_array_mut().unwrap() {
        h.as_object_mut().unwrap().remove("secret");
    }
    v
}
pub fn change(app: &App, name: &str, a: &Value) -> Result<Value> {
    let mut vault = app.vault.lock().unwrap();
    let mut next = vault.clone();
    let result = if name.starts_with("group.") {
        let groups = next["groups"].as_array_mut().context("无效分组列表")?;
        let label = arg(a, "label")?.trim();
        ensure!(!label.is_empty(), "请输入分组名称");
        if name == "group.create" {
            ensure!(!groups.iter().any(|g| g == label), "分组已存在");
            groups.push(json!(label));
        } else {
            let pos = groups
                .iter()
                .position(|g| g == label)
                .context("分组不存在")?;
            let replacement = if name == "group.rename" {
                let new = arg(a, "newLabel")?.trim();
                ensure!(
                    !new.is_empty() && !groups.iter().any(|g| g == new),
                    "分组名称为空或已存在"
                );
                groups[pos] = json!(new);
                new
            } else {
                ensure!(a["confirm"] == true, "请确认移除分组");
                groups.remove(pos);
                ""
            };
            for h in next["hosts"].as_array_mut().unwrap() {
                if h["group"] == label {
                    h["group"] = json!(replacement)
                }
            }
        }
        json!(true)
    } else {
        change_item(&mut next, name, a)?
    };
    collect_groups(&mut next)?;
    let tmp = app.dir.join("vault.tmp");
    fs::write(&tmp, protect(&serde_json::to_vec(&next)?, true)?)?;
    fs::rename(tmp, app.dir.join("vault.dat"))?;
    *vault = next;
    Ok(result)
}
fn change_item(next: &mut Value, name: &str, a: &Value) -> Result<Value> {
    let host = name.starts_with("host.");
    let list = next[if host { "hosts" } else { "snippets" }]
        .as_array_mut()
        .unwrap();
    let id = if a["id"].as_str().unwrap_or("").is_empty() {
        uid()
    } else {
        arg(a, "id")?.to_owned()
    };
    let old = list.iter().find(|v| v["id"] == id).cloned();
    if name.ends_with("delete") {
        ensure!(a["confirm"] == true && old.is_some(), "请确认删除有效记录");
        list.retain(|v| v["id"] != id);
    } else {
        let label = arg(a, "label")?;
        let item = if host {
            let address = arg(a, "address")?;
            let port = a["port"].as_u64().unwrap_or(22);
            ensure!((1..=65535).contains(&port), "端口无效");
            let user = arg(a, "user")?;
            let key = a["key"].as_str().unwrap_or("");
            let fingerprint = arg(a, "fingerprint")?;
            let secret = match a["secret"].as_str() {
                Some(s) if !s.is_empty() || !key.is_empty() => s,
                _ => {
                    let h = old.as_ref().context("请输入密码或指定私钥及口令")?;
                    ensure!(
                        h["address"] == address
                            && h["port"] == port
                            && h["user"] == user
                            && h["key"] == key
                            && h["fingerprint"] == fingerprint,
                        "变更连接信息后请重新输入凭据"
                    );
                    h["secret"].as_str().unwrap()
                }
            };
            json!({"id":id,"label":label,"address":address,"port":port,"user":user,"key":key,"secret":secret,"fingerprint":fingerprint,"group":a["group"].as_str().unwrap_or("")})
        } else {
            json!({"id":id,"label":label,"command":arg(a,"command")?})
        };
        if let Some(v) = list.iter_mut().find(|v| v["id"] == id) {
            *v = item
        } else {
            list.push(item)
        }
    }
    Ok(json!({"id":id}))
}
