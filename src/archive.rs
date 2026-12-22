//! Browse in memory. Entry names never become local paths or shell arguments.
use super::*;
use flate2::{Compression, read::MultiGzDecoder, write::GzEncoder};
use ssh2::Sftp;
use std::{
    collections::HashSet,
    io::{Cursor, Read, Write},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const PACK: usize = 128 << 20;
const EXPANDED: usize = 256 << 20;
const COUNT: usize = 50_000;

#[derive(PartialEq, Clone, Copy)]
enum Kind {
    Zip,
    Tar,
    Tgz,
    Gz,
}
fn kind(path: &str) -> Result<Kind> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        return Ok(Kind::Tgz);
    }
    match lower.rsplit('.').next() {
        Some("zip" | "jar" | "war" | "ear") => Ok(Kind::Zip),
        Some("tar") => Ok(Kind::Tar),
        Some("gz") => Ok(Kind::Gz),
        _ => bail!("不支持该归档格式"),
    }
}
fn limited(input: impl Read, max: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    input.take(max as u64 + 1).read_to_end(&mut out)?;
    ensure!(out.len() <= max, "超过 {} MiB 处理上限", max >> 20);
    Ok(out)
}
fn gzip(input: &[u8]) -> Result<Vec<u8>> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(input)?;
    Ok(enc.finish()?)
}
struct Item {
    name: String,
    size: u64,
    dir: bool,
    regular: bool,
    index: usize,
}
struct Bundle<'a> {
    kind: Kind,
    data: std::borrow::Cow<'a, [u8]>,
    items: Vec<Item>,
    readonly: &'static str,
}
impl<'a> Bundle<'a> {
    fn parse(k: Kind, raw: &'a [u8], path: &str) -> Result<Self> {
        let data = match k {
            Kind::Zip | Kind::Tar => std::borrow::Cow::Borrowed(raw),
            Kind::Tgz | Kind::Gz => {
                std::borrow::Cow::Owned(limited(MultiGzDecoder::new(raw), EXPANDED)?)
            }
        };
        let mut items = Vec::new();
        let mut readonly = "";
        match k {
            Kind::Zip => {
                let z = ZipArchive::new(Cursor::new(&data[..]))?;
                ensure!(z.len() <= COUNT, "包内条目超过 50000");
                if z.offset() != 0 || !data.starts_with(b"PK") {
                    readonly = "带启动前缀的归档仅支持预览"
                }
                let mut compressed = 0u64;
                for i in 0..z.len() {
                    let f = z.by_index_data(i)?;
                    compressed = compressed.saturating_add(f.compressed_size());
                    ensure!(compressed <= raw.len() as u64, "ZIP 条目大小异常");
                    let name = f.name()?.into_owned();
                    let upper = name.to_ascii_uppercase();
                    if let Some(base) = upper.strip_prefix("META-INF/") {
                        if base.starts_with("SIG-")
                            || [".SF", ".RSA", ".DSA", ".EC"]
                                .iter()
                                .any(|ext| base.ends_with(ext))
                        {
                            readonly = "检测到签名文件，仅支持预览";
                        }
                    }
                    if f.encrypted() {
                        readonly = "加密归档仅支持浏览未加密条目"
                    }
                    items.push(Item {
                        name,
                        size: f.size(),
                        dir: f.is_dir(),
                        regular: f.is_file() && !f.is_symlink() && !f.encrypted(),
                        index: i,
                    });
                }
            }
            Kind::Tar | Kind::Tgz => {
                let mut archive = tar::Archive::new(Cursor::new(&data[..]));
                for (index, entry) in archive.entries_with_seek()?.enumerate() {
                    ensure!(index < COUNT, "包内条目超过 50000");
                    let e = entry?;
                    let ty = e.header().entry_type();
                    let name = String::from_utf8(e.path_bytes().into_owned())
                        .context("TAR 路径不是 UTF-8")?;
                    let size = e.size();
                    ensure!(
                        e.raw_file_position()
                            .checked_add(size)
                            .is_some_and(|n| n <= data.len() as u64),
                        "TAR 条目已截断"
                    );
                    items.push(Item {
                        name,
                        size,
                        dir: ty.is_dir(),
                        regular: ty.is_file(),
                        index,
                    });
                }
            }
            Kind::Gz => {
                let base = path.rsplit('/').next().unwrap_or("file.gz");
                items.push(Item {
                    name: base[..base.len() - 3].to_owned(),
                    size: data.len() as u64,
                    dir: false,
                    regular: true,
                    index: 0,
                })
            }
        }
        let mut seen = HashSet::new();
        let mut total = 0;
        for item in &items {
            let name = &item.name;
            total += name.len();
            ensure!(total <= 8 << 20 && name.len() <= 4096, "归档路径过长");
            ensure!(
                !name.starts_with('/')
                    && !name.contains(['\\', '\0'])
                    && !name.split('/').any(|p| p == ".."),
                "检测到不安全的包内路径"
            );
            ensure!(seen.insert(name), "包内存在重名路径，无法确定目标");
        }
        Ok(Self {
            kind: k,
            data,
            items,
            readonly,
        })
    }
    fn item(&self, name: &str) -> Result<&Item> {
        let item = self
            .items
            .iter()
            .find(|e| e.name == name)
            .context("归档中未找到文件")?;
        ensure!(item.regular, "不支持读取目录、特殊文件、链接或加密文件");
        ensure!(item.size <= TEXT_LIMIT as u64, "条目超过 32 MiB");
        Ok(item)
    }
    fn read(&self, item: &Item) -> Result<Vec<u8>> {
        let bytes = match self.kind {
            Kind::Zip => {
                let mut archive = ZipArchive::new(Cursor::new(&self.data[..]))?;
                limited(archive.by_index(item.index)?, TEXT_LIMIT)?
            }
            Kind::Tar | Kind::Tgz => {
                let mut arch = tar::Archive::new(Cursor::new(&self.data[..]));
                let entry = arch
                    .entries_with_seek()?
                    .nth(item.index)
                    .context("条目不存在")??;
                limited(entry, TEXT_LIMIT)?
            }
            Kind::Gz => self.data.to_vec(),
        };
        ensure!(bytes.len() as u64 == item.size, "条目长度不正确");
        Ok(bytes)
    }
    fn replace(&self, item: &Item, text: &[u8]) -> Result<Vec<u8>> {
        ensure!(self.readonly.is_empty(), "{}", self.readonly);
        ensure!(
            text.len() <= TEXT_LIMIT && !text.contains(&0),
            "仅允许写入 32 MiB 内的文本"
        );
        let old = self.read(item)?;
        ensure!(
            !old.contains(&0) && std::str::from_utf8(&old).is_ok(),
            "二进制文件仅支持预览"
        );
        match self.kind {
            Kind::Zip => {
                let mut source = ZipArchive::new(Cursor::new(&self.data[..]))?;
                let mut out = ZipWriter::new(Cursor::new(Vec::new()));
                out.set_raw_comment(source.comment().into())?;
                for i in 0..source.len() {
                    let f = source.by_index_raw(i)?;
                    if i == item.index {
                        let mut options =
                            SimpleFileOptions::default().compression_method(f.compression());
                        if let Some(m) = f.unix_mode() {
                            options = options.unix_permissions(m)
                        }
                        if let Some(t) = f.last_modified() {
                            options = options.last_modified_time(t)
                        }
                        out.start_file(&item.name, options)?;
                        out.write_all(text)?;
                    } else {
                        out.raw_copy_file(f)?
                    }
                }
                Ok(out.finish()?.into_inner())
            }
            Kind::Tar | Kind::Tgz => {
                // Splice only the target header and padded contents; preserve all other metadata.
                let mut arch = tar::Archive::new(Cursor::new(&self.data[..]));
                let mut e = arch
                    .entries_with_seek()?
                    .nth(item.index)
                    .context("条目不存在")??;
                if let Some(pax) = e.pax_extensions()? {
                    for attr in pax {
                        ensure!(attr?.key_bytes() != b"size", "带 PAX size 扩展的文件只读")
                    }
                }
                let header = e.raw_header_position() as usize;
                let next =
                    e.raw_file_position() as usize + (item.size as usize).next_multiple_of(512);
                ensure!(next <= self.data.len(), "缺少 TAR 填充");
                let mut h = e.header().clone();
                h.set_size(text.len() as u64);
                h.set_cksum();
                let mut out = self.data[..header].to_vec();
                out.extend_from_slice(h.as_bytes());
                out.extend_from_slice(text);
                out.resize(out.len().next_multiple_of(512), 0);
                out.extend_from_slice(&self.data[next..]);
                ensure!(out.len() <= EXPANDED, "重建后超过 256 MiB");
                if self.kind == Kind::Tgz {
                    gzip(&out)
                } else {
                    Ok(out)
                }
            }
            Kind::Gz => gzip(text),
        }
    }
}

pub fn handle(s: &Sftp, tool: &str, a: &Value, path: &Path) -> Result<Value> {
    let src = arg(a, "path")?;
    let k = kind(src)?;
    ensure!(
        s.stat(path)?.size.unwrap_or(0) <= PACK as u64,
        "归档超过 128 MiB，请下载处理"
    );
    let raw = limited(s.open(path)?, PACK)?;
    let rev = revision(&raw);
    if tool == "archive.save" || a.get("revision").is_some() {
        ensure!(
            arg(a, "revision")? == rev,
            "源归档已变化，请重新打开。未写入任何文件"
        );
    }
    let pack = Bundle::parse(k, &raw, src)?;
    if tool == "archive.list" {
        let rows = pack
            .items
            .iter()
            .map(|i| json!({"name":i.name,"dir":i.dir,"size":i.size,"regular":i.regular}))
            .collect::<Vec<_>>();
        return Ok(json!({"entries":rows,"revision":rev,"readonly":pack.readonly}));
    }
    let entry = pack.item(arg(a, "entry")?)?;
    if tool == "archive.read" {
        let bytes = pack.read(entry)?;
        if !bytes.contains(&0)
            && let Ok(text) = std::str::from_utf8(&bytes)
        {
            return Ok(json!({"text":text,"revision":rev,"readonly":pack.readonly}));
        }
        let hex = bytes
            .chunks(16)
            .take(256)
            .enumerate()
            .map(|(n, row)| {
                format!(
                    "{:08x}   {}",
                    n * 16,
                    row.iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        return Ok(
            json!({"hex":hex,"size":bytes.len(),"readonly":"二进制预览 · 最多显示前 4 KiB","revision":rev}),
        );
    }
    let dest = arg(a, "dest")?;
    ensure!(
        dest != src
            && src.starts_with('/')
            && dest.rsplit_once('/').map(|p| p.0) == src.rsplit_once('/').map(|p| p.0)
            && !dest.contains(['\\', '\0'])
            && kind(dest)? == k,
        "请选择同目录、同格式的新文件名"
    );
    let text = a["text"].as_str().context("缺少 text")?;
    let output = pack.replace(entry, text.as_bytes())?;
    ensure!(output.len() <= PACK, "新包超过 128 MiB");
    let check = Bundle::parse(k, &output, dest)?;
    ensure!(check.items.len() == pack.items.len(), "新包条目数不符");
    let edited = if k == Kind::Gz {
        &check.items[0]
    } else {
        check.item(&entry.name)?
    };
    ensure!(check.read(edited)? == text.as_bytes(), "新包校验失败");
    let mut file =
        remote::create(s, Path::new(dest)).context("无法创建新包，请检查权限和文件名是否重复")?;
    file.write_all(&output)?;
    file.close()?;
    Ok(json!({"path":dest,"bytes":output.len(),"revision":revision(&output)}))
}
