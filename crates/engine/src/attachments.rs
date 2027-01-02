use crate::{
    mentions::{self, Gives},
    storage::Paths,
    *,
};
use argonaut_platform::tools;
use std::{
    fs::Permissions, io::Read, os::unix::fs::PermissionsExt, path::Path, process::Stdio,
    time::Duration,
};
use tokio::{fs, process::Command, time::timeout};
pub async fn out(cmd: std::process::Command, secs: u64, limit: usize) -> String {
    let Ok(Ok(out)) = timeout(
        Duration::from_secs(secs),
        Command::from(cmd)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    text.chars()
        .skip(text.chars().count().saturating_sub(limit))
        .collect::<String>()
        .trim()
        .into()
}
fn temporary(folder: &Path, ext: &str) -> std::io::Result<tempfile::NamedTempFile> {
    storage::private(folder)?;
    tempfile::Builder::new()
        .prefix("")
        .rand_bytes(12)
        .suffix(ext)
        .tempfile_in(folder)
}
async fn picture(paths: &Paths, kinds: &str) -> Option<tempfile::NamedTempFile> {
    let types: Vec<_> = kinds.split_whitespace().collect();
    if types.iter().any(|k| k.starts_with("text/plain")) {
        return None;
    }
    let mime = if types.contains(&"image/png") {
        "image/png"
    } else {
        types.iter().find(|k| k.starts_with("image/"))?
    };
    let ext = mime.split('/').nth(1)?.split('+').next()?;
    if !ext.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return None;
    }
    let file = temporary(&paths.state.join("made"), &format!("-picture.{ext}")).ok()?;
    let result = timeout(
        Duration::from_secs(20),
        Command::from(tools::clip_picture(mime))
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(file.reopen().ok()?)
            .status(),
    )
    .await
    .ok()?
    .ok()?;
    if result.success() && file.as_file().metadata().ok()?.len() > 0 {
        Some(file)
    } else {
        None
    }
}
pub async fn paste(paths: &Paths) -> V {
    let kinds = out(tools::clip_kinds(), 15, 6000).await;
    if kinds.split_whitespace().any(|t| t == "text/uri-list") {
        let mut files = vec![];
        for u in out(tools::clip_files(), 15, 100_000)
            .await
            .split_whitespace()
        {
            if u.starts_with("file:///")
                && let Ok(url) = reqwest::Url::parse(u)
                && let Ok(path) = url.to_file_path()
                && fs::metadata(&path).await.is_ok_and(|m| m.is_file())
            {
                files.push(path)
            }
        }
        if !files.is_empty() {
            return json!(files);
        }
    }
    if let Some(file) = picture(paths, &kinds).await
        && let Ok((_, path)) = file.keep()
    {
        return json!([path]);
    }
    V::Null
}
struct Probe {
    name: String,
    size: u64,
    mime: &'static str,
    ext: String,
    convert: bool,
    text: Option<String>,
    pdf: bool,
}
impl Probe {
    // Classification only: reads the file, writes nothing and starts no helper.
    async fn of(paths: &Paths, path: &Path) -> Result<Self, String> {
        let mut name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        if path.parent() == Some(&paths.state.join("made")) {
            name = regex::Regex::new(r"^(?:\d\d-\d\d-\d\d-[0-9a-f]{4}|[a-zA-Z0-9]{12})-")
                .unwrap()
                .replace(&name, "")
                .into_owned()
        }
        let meta = fs::metadata(path)
            .await
            .map_err(|_| format!("{name} is gone"))?;
        if !meta.is_file() {
            return Err(format!("{name} is not a file"));
        }
        let size = meta.len();
        if size > 200_000_000 {
            return Err(format!("{name} is too large: {} mb", size / 1_000_000));
        }
        let source = path.to_owned();
        let err = || format!("{name}: could not read file");
        let head = tokio::task::spawn_blocking(move || {
            let mut buf = Vec::new();
            std::fs::File::open(source)?
                .take(4096)
                .read_to_end(&mut buf)?;
            Ok::<_, std::io::Error>(buf)
        })
        .await
        .map_err(|_| err())?
        .map_err(|_| err())?;
        let mime = if head.starts_with(b"\x89PNG") {
            "image/png"
        } else if head.starts_with(b"\xff\xd8\xff") {
            "image/jpeg"
        } else if head.starts_with(b"GIF8") {
            "image/gif"
        } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
            "image/webp"
        } else {
            ""
        };
        let ext = path
            .extension()
            .map(|e| {
                format!(
                    ".{}",
                    e.to_string_lossy()
                        .to_lowercase()
                        .chars()
                        .take(11)
                        .collect::<String>()
                )
            })
            .unwrap_or_default();
        let convert = (!mime.is_empty() && size >= 3_600_000)
            || mime.is_empty()
                && matches!(
                    ext.as_str(),
                    ".bmp" | ".svg" | ".avif" | ".heic" | ".heif" | ".tif" | ".tiff" | ".jxl"
                );
        let pdf = !convert && mime.is_empty() && head.starts_with(b"%PDF");
        if pdf && size > 22_000_000 {
            return Err(format!(
                "{name} is too large for the servers: {} mb, 22 at most",
                size / 1_000_000
            ));
        }
        let mut text = None;
        if !convert && mime.is_empty() && !pdf && size < 1_200_000 && !head.contains(&0) {
            let data = fs::read(path).await.map_err(|_| err())?;
            let decoded = match std::str::from_utf8(&data) {
                Ok(v) => v.strip_prefix('\u{feff}').unwrap_or(v).to_owned(),
                Err(_) => encoding_rs::WINDOWS_1251.decode(&data).0.into_owned(),
            };
            text = (decoded.chars().count() <= 300000).then_some(decoded)
        }
        Ok(Self {
            name,
            size,
            mime,
            ext,
            convert,
            text,
            pdf,
        })
    }
}
/// Describe a draft file as Send would, from the original and without a copy.
pub async fn peek(paths: &Paths, path: &Path) -> Result<V, String> {
    let p = Probe::of(paths, path).await?;
    let mut info = json!({"name":p.name,"path":path,"size":p.size});
    if p.convert {
        info["kind"] = json!("convert")
    } else if !p.mime.is_empty() {
        info["kind"] = json!("image");
        info["mime"] = json!(p.mime)
    } else if p.pdf {
        info["kind"] = json!("pdf")
    } else if let Some(text) = p.text {
        info["kind"] = json!("text");
        info["inline"] = json!(text)
    } else {
        info["kind"] = json!("other")
    }
    Ok(info)
}
pub async fn attach(paths: &Paths, id: &str, path: &Path) -> Result<V, String> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid chat".into());
    }
    let Probe {
        name,
        size,
        mime,
        ext,
        convert,
        text,
        pdf,
    } = Probe::of(paths, path).await?;
    if !convert && mime.is_empty() && !pdf && text.is_none() {
        return Ok(json!({"name":name,"path":path,"size":size,"kind":"other"}));
    }
    let folder = paths.state.join("files").join(id);
    let err = format!("{name}: could not read file");
    let file = temporary(&folder, if convert { ".jpg" } else { &ext }).map_err(|_| err.clone())?;
    let mut info = json!({"name":name,"path":file.path(),"size":size});
    if convert {
        let result = timeout(
            Duration::from_secs(60),
            Command::from(tools::jpeg(path, file.path()))
                .kill_on_drop(true)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .stdout(Stdio::null())
                .status(),
        )
        .await;
        if !matches!(result,Ok(Ok(v)) if v.success())
            || !fs::metadata(file.path()).await.is_ok_and(|m| m.len() > 0)
        {
            return Err(format!("{name}: this picture could not be read"));
        }
        // Some programs put a new file in the place of ours, open to everybody.
        fs::set_permissions(file.path(), Permissions::from_mode(0o600))
            .await
            .map_err(|_| err.clone())?;
        info["kind"] = json!("image");
        info["mime"] = json!("image/jpeg")
    } else if let Some(text) = text {
        fs::write(file.path(), text)
            .await
            .map_err(|_| err.clone())?;
        info["kind"] = json!("text")
    } else {
        info["kind"] = json!(if pdf { "pdf" } else { "image" });
        if !pdf {
            info["mime"] = json!(mime)
        }
        let mut src = fs::File::open(path).await.map_err(|_| err.clone())?;
        let mut dst = fs::File::from_std(file.reopen().map_err(|_| err.clone())?);
        tokio::io::copy(&mut src, &mut dst)
            .await
            .map_err(|_| err.clone())?;
        dst.sync_all().await.map_err(|_| err.clone())?
    }
    file.keep().map_err(|_| err)?;
    Ok(info)
}
/// So many letters of a clipboard go along.
const HELD: usize = 20_000;
fn held(text: &str) -> String {
    let text = text.trim();
    format!(
        "Clipboard:\n{}",
        if text.is_empty() { "(no text)" } else { text }
    )
}
async fn context(paths: &Paths, name: &str, window: &V) -> String {
    match name {
        "clipboard" => {
            held(&out(tools::clip_text(), 15, HELD).await)
        }
        "window" => format!(
            "Focused window: {}",
            if window.is_object() {
                format!("{}: {}", s(&window["app"]), s(&window["title"]))
            } else {
                "none".into()
            }
        ),
        // a talk without hands
        "spoken" => "The user has said this aloud, and hears your answer read aloud by a voice instead of reading it. \
Words may have been heard wrongly: take what fits. Answer like one speaks: short, in plain sentences, the result first. \
No tables, lists, headings, links or blocks of code unless they are asked for; what has to be seen goes into a file."
            .into(),
        "logs" => format!(
            "Warnings and errors of the last hour:\n{}",
            out(tools::logs(), 15, 14000).await
        ),
        "updates" => {
            let found = fs::read(paths.state.parent().unwrap().join("qs-updates.json"))
                .await
                .ok()
                .and_then(|b| serde_json::from_slice::<V>(&b).ok())
                .unwrap_or_default();
            if !found["repo"].is_array() || !found["aur"].is_array() {
                return "Pending updates: unknown".into();
            }
            format!(
                "Pending updates:\n{}",
                list(&found["repo"])
                    .iter()
                    .chain(list(&found["aur"]))
                    .map(|p| format!("{} {} -> {}", s(&p["name"]), s(&p["old"]), s(&p["new"])))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        }
        _ => String::new(),
    }
}
/// What the question names with an `@`. `root` is set by the engine, never by a window.
pub async fn named(paths: &Paths, c: &V) -> Vec<Gives> {
    let (home, c) = (paths.home.clone(), pick(c, &["root", "text", "named"]));
    tokio::task::spawn_blocking(move || {
        let root = c["root"].as_str().map(Path::new);
        mentions::expand(root, &home, s(&c["text"]), list(&c["named"]))
    })
    .await
    .unwrap_or_default()
}
pub async fn prepare(paths: &Paths, id: &str, c: &V) -> Result<V, String> {
    let mut kept = vec![];
    let mut extra = vec![];
    let result = async {
        if list(&c["with"]).contains(&json!("screenshot")) {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let shot = temporary(&paths.state.join("made"), "-screenshot.png")
                .map_err(|_| "the screenshot did not work")?;
            let result = timeout(
                Duration::from_secs(15),
                Command::from(tools::screenshot(shot.path()))
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .stdout(Stdio::null())
                    .kill_on_drop(true)
                    .status(),
            )
            .await;
            let _ = protocol::emit(json!({"shot":true}));
            if !matches!(result,Ok(Ok(v)) if v.success()) {
                return Err("the screenshot did not work".to_owned());
            }
            kept.push(attach(paths, id, shot.path()).await?)
        }
        for name in list(&c["with"]) {
            if name == "screenshot" {
                continue;
            }
            if name == "clipboard"
                && let Some(text) = c["clip"].as_str()
            {
                extra.push(
                    json!({"name":name,"text":held(&text.chars().take(HELD).collect::<String>())}),
                )
            } else if name == "clipboard"
                && let Some(pic) = picture(paths, &out(tools::clip_kinds(), 15, 6000).await).await
            {
                kept.push(attach(paths, id, pic.path()).await?)
            } else if let Some(text) = c["shells"].get(s(name)) {
                extra.push(json!({"name":"terminal","text":text}))
            } else {
                extra.push(json!({"name":name,"text":context(paths,s(name),&c["window"]).await}))
            }
        }
        // things on a screen that the user has pointed at
        for p in list(&c["pointed"]).iter().take(20) {
            let text: String = s(&p["text"]).chars().take(HELD).collect();
            extra.push(json!({"name":p["name"],"text":text,"point":true}))
        }
        for file in list(&c["files"]) {
            kept.push(attach(paths, id, Path::new(s(file))).await?)
        }
        for one in named(paths, c).await {
            match one {
                Gives::Text(v) => extra.push(v),
                Gives::File(path) => kept.push(attach(paths, id, &path).await?),
            }
        }
        Ok(())
    }
    .await;
    if let Err(e) = result {
        for file in kept {
            if file["kind"] != "other" {
                let _ = fs::remove_file(s(&file["path"])).await;
            }
        }
        return Err(e);
    }
    Ok(
        json!({"id":token(),"role":"user","text":s(&c["text"]).trim(),"files":kept,"context":extra,"at":millis()}),
    )
}
