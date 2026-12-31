//! Private pipe for shell-wall. No chat writer, session grants or tool dispatch.
use crate::{generation::Request, protocol::emit, stream::Error, *};
use std::io::{self, Read};
fn send(v: V) -> Result<(), String> {
    emit(v).map_err(|_| "wallpaper client closed".into())
}
fn route(cfg: &V, input: &V) -> Result<(String, Request), String> {
    let role = s(&input["role"]);
    let reference = match role {
        "image" => s(&cfg["image"]),
        "look" => [s(&input["model"]), s(&cfg["look"]), s(&cfg["model"])]
            .into_iter()
            .find(|r| !r.is_empty())
            .unwrap_or_default(),
        _ => return Err("invalid wallpaper role".into()),
    };
    if role == "image" && reference.is_empty() {
        return Err("no image model is picked: settings, ai".into());
    }
    let req = Request::resolve(cfg, reference, false)?;
    let target = format!("{}/{}", s(&req.provider["id"]), req.model);
    if let Some(previous) = input.get("target")
        && previous != &target
    {
        return Err("the wallpaper model changed: try again".into());
    }
    Ok((target, req))
}
async fn look(mut req: Request, c: &V, client: &reqwest::Client) -> Result<(), String> {
    let pics = list(&c["pictures"]);
    let mut content = vec![];
    for pic in pics {
        let data = pic.as_str().ok_or("invalid picture")?;
        content.push(req.api().file(
            &json!({"kind":"image","mime":"image/jpeg","name":"p.jpg"}),
            data.into(),
        ))
    }
    content.push(json!({"type":"text","text":s(&c["text"])}));
    let mut text = String::new();
    let messages = [json!({"role":"user","content":content})];
    let result = req
        .ask(client, &[], &messages, |kind, chunk, _| {
            if kind == "text" {
                text += chunk
            }
        })
        .await;
    if let Err(e) = result {
        if let Error::Http(f) = &e
            && !pics.is_empty()
            && matches!(f.status, 400 | 404 | 415 | 422)
            && ["image", "vision", "multimodal", "media"]
                .iter()
                .any(|w| f.text.to_lowercase().contains(w))
        {
            return Err(format!(
                "{} does not see pictures: pick another model",
                req.model
            ));
        }
        return Err(e.message());
    }
    send(json!({"text":text}))
}
fn image(e: V) -> Result<(), String> {
    if !e["error"].is_null() {
        return Err("the server could not draw this picture".into());
    }
    let d = list(&e["data"]).first().unwrap_or(&e);
    if let Some(data) = d["b64_json"].as_str() {
        send(json!({"b64_json":data,"type":s(&e["type"])}))?
    } else if let Some(url) = d["url"].as_str() {
        send(json!({"url":url}))?
    }
    Ok(())
}
async fn draw(req: Request, c: &V, client: &reqwest::Client) -> Result<(), String> {
    let mut body = pick(
        &c["body"],
        &[
            "prompt",
            "quality",
            "size",
            "partial_images",
            "stream",
            "output_format",
        ],
    );
    body["model"] = json!(req.model);
    body["n"] = json!(1);
    let mut response = match providers::request(
        client,
        &req.provider,
        "/images/generations",
        Some(&body),
        true,
        420,
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return send(json!({"error":e.message(),"status":e.status})),
    };
    if response
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .is_some_and(|s| s.contains("json"))
    {
        let data = providers::bytes(response, 96 * 1024 * 1024)
            .await
            .map_err(|e| e.message())?;
        image(serde_json::from_slice(&data).map_err(|_| "the answer broke off")?)?
    } else {
        let mut frames = stream::Frames::default();
        while let Some(chunk) = response.chunk().await.map_err(|_| "the answer broke off")? {
            frames
                .push(&chunk, |e| image(e).map_err(Error::Rejected))
                .map_err(|e| e.message())?;
            if frames.done {
                break;
            }
        }
    }
    send(json!({"done":true}))
}
async fn handle(paths: storage::Paths) -> Result<(), String> {
    let mut data = vec![];
    io::stdin()
        .take(64 * 1024 * 1024)
        .read_to_end(&mut data)
        .map_err(|_| "invalid wallpaper request")?;
    let c: V = serde_json::from_slice(&data).map_err(|_| "invalid wallpaper request")?;
    let cfg = storage::read(&paths.config).unwrap_or_default();
    let (target, req) = route(&cfg, &c)?;
    if c["resolve"] == true {
        return send(json!({"target":target,"name":req.provider["name"],"model":req.model}));
    }
    if c["target"] != target {
        return Err("missing wallpaper route".into());
    }
    let client = providers::client()?;
    if c["role"] == "look" {
        look(req, &c, &client).await
    } else {
        draw(req, &c, &client).await
    }
}
pub fn run(paths: storage::Paths) -> io::Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    if let Err(error) = rt.block_on(handle(paths)) {
        emit(json!({"error":error}))?
    }
    Ok(())
}
