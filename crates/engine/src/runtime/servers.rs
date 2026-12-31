//! Adding, looking at and switching MCP servers and helpers.
use super::*;

impl Owner {
    /// `web {on, search, searx, check}`: may the agent look things up, and by whom.
    pub(super) fn online(&mut self, c: &V) -> io::Result<()> {
        let mut next = self.cfg.clone();
        let own = &mut next["agent"]["web"];
        if let Some(on) = c["on"].as_bool() {
            own["on"] = json!(on)
        }
        if let Some(by @ ("auto" | "searx")) = c["search"].as_str() {
            own["search"] = json!(by)
        }
        if let Some(address) = c["searx"].as_str() {
            own["searx"] = json!(config::tidy(address))
        }
        if next != self.cfg && self.commit(next)? {
            self.preview.invalidate()
        }
        if c["check"] == true {
            let (web, client, tx) = (web::Web::of(&self.cfg), self.http.clone(), self.tx.clone());
            tokio::spawn(async move {
                let found = web.search(&client, None, "weather").await;
                let data = match found {
                    Ok(f) => {
                        json!({"ok":true,"text":format!("it works, {} results", f.links.len())})
                    }
                    Err(e) => json!({"ok":false,"text":e}),
                };
                let _ = tx.send(Event::Say(json!({"web":data}))).await;
            });
        }
        Ok(())
    }
    /// `fence {on, net, open: path, write, close: path}`: what commands of a project may reach.
    pub(super) fn fence(&mut self, c: &V) -> io::Result<()> {
        let mut next = self.cfg.clone();
        let own = &mut next["agent"]["fence"];
        for name in ["on", "net"] {
            if let Some(on) = c[name].as_bool() {
                own[name] = json!(on)
            }
        }
        let mut also = list(&own["also"]).to_vec();
        let mut error = V::Null;
        if let Some(path) = c["open"].as_str() {
            match fence::folder(&self.paths, path) {
                Err(e) => error = json!(e),
                Ok(path) => {
                    let row = json!({"path":path,"write":c["write"]==true});
                    match also.iter().position(|a| a["path"] == row["path"]) {
                        Some(i) => also[i] = row,
                        None if also.len() < 20 => also.push(row),
                        None => error = json!("There are 20 folders already"),
                    }
                }
            }
        }
        if let Some(path) = c["close"].as_str() {
            also.retain(|a| a["path"] != path)
        }
        if !also.is_empty() || own["also"].is_array() {
            own["also"] = V::Array(also)
        }
        if next != self.cfg && self.commit(next)? {
            self.preview.invalidate()
        }
        emit(json!({"fence":{"missing":fence::missing(),"error":error}}))
    }
    pub(super) fn servers(&mut self, c: &V) -> io::Result<()> {
        let mut own = list(&self.cfg["agent"]["mcp"]).to_vec();
        let at = own.iter().position(|v| v["id"] == c["id"]);
        match (s(&c["act"]), at) {
            ("", _) => {}
            ("save", _) => {
                let v = match mcp::checked(&c["server"]) {
                    Ok(v) => v,
                    Err(e) => return emit(json!({"note":e})),
                };
                self.close(&v);
                match own.iter().position(|o| o["id"] == v["id"]) {
                    Some(i) => own[i] = v,
                    None if own.len() < 20 => own.push(v),
                    None => return emit(json!({"note":"There are 20 servers already"})),
                }
            }
            ("drop", Some(i)) => {
                self.close(&own[i]);
                own.remove(i);
            }
            ("off", Some(i)) => {
                self.close(&own[i]);
                own[i]["on"] = json!(false)
            }
            // Starts the program and lists its tools. It is a click of the user every time.
            ("look", Some(i)) => {
                let (server, pool, paths, tx) = (
                    own[i].clone(),
                    self.mcp.clone(),
                    self.paths.clone(),
                    self.tx.clone(),
                );
                tokio::spawn(async move {
                    pool.close(s(&server["id"])).await;
                    let mut out = json!({"id":server["id"]});
                    match pool.tools(&paths, &server).await {
                        Ok(tools) => {
                            out["seal"] = json!(mcp::seal(&server, &tools));
                            out["tools"] = json!(tools)
                        }
                        Err(e) => out["error"] = json!(e),
                    }
                    pool.close(s(&server["id"])).await;
                    let _ = tx.send(Event::Say(json!({"mcp-look":out}))).await;
                });
                return Ok(());
            }
            ("on", Some(i)) => {
                let tools = list(&c["tools"]);
                if tools.is_empty() || c["seal"] != mcp::seal(&own[i], tools) {
                    return emit(json!({"note":"Look at the tools of this server first"}));
                }
                own[i]["tools"] = json!(tools);
                own[i]["off"] = json!(list(&c["off"]));
                own[i]["approved"] = c["seal"].clone();
                own[i]["on"] = json!(true)
            }
            _ => return emit(json!({"note":"There is no such server"})),
        }
        if own != list(&self.cfg["agent"]["mcp"]) {
            let mut next = self.cfg.clone();
            next["agent"]["mcp"] = json!(own);
            self.commit(next)?;
        }
        let rows: Vec<V> = own
            .iter()
            .map(|v| {
                let mut r = pick(v, &["id", "argv", "env", "on", "off"]);
                r["active"] = json!(mcp::active(v));
                r["tools"] = json!(
                    list(&v["tools"])
                        .iter()
                        .map(|t| pick(t, &["name", "description"]))
                        .collect::<Vec<_>>()
                );
                r
            })
            .collect();
        emit(json!({"mcp":{"rows":rows}}))
    }
    fn close(&self, server: &V) {
        let (pool, id) = (self.mcp.clone(), s(&server["id"]).to_owned());
        tokio::spawn(async move { pool.close(&id).await });
    }
    pub(super) fn crew(&mut self, c: &V) -> io::Result<()> {
        let mode = c["mode"].as_str();
        if let Some(id) = c["chat"].as_str() {
            let Some(mut chat) = self.chats.items.get(id).cloned() else {
                return emit(json!({"note":"Choose a chat first"}));
            };
            if self.busy(id) {
                return emit(json!({"note":"Wait for this run to finish"}));
            }
            match mode {
                Some("default") => {
                    remove(&mut chat, "workers");
                }
                Some("auto" | "ask" | "off") => chat["workers"] = c["mode"].clone(),
                _ => return emit(json!({"note":"Choose how helpers should start"})),
            }
            if self.chats.save(&chat).is_err() {
                return emit(json!({"note":"Could not update chat storage"}));
            }
            self.chats.items.insert(id.into(), chat);
            self.preview.invalidate();
            return emit(json!({"workers":{"chat":id,"mode":mode}}));
        }
        let mut next = self.cfg.clone();
        let own = &mut next["agent"]["workers"];
        for k in ["on", "isolate"] {
            if let Some(b) = c[k].as_bool() {
                own[k] = json!(b);
            }
        }
        if let Some(m @ ("auto" | "ask" | "off")) = mode {
            own["mode"] = json!(m);
        }
        if let Some(m) = c["model"].as_str() {
            match s(&c["role"]) {
                "" => own["model"] = json!(m),
                role @ ("explore" | "review" | "implement") => own["roles"][role] = json!(m),
                _ => return emit(json!({"note":"Unknown helper role"})),
            }
        }
        for (k, max) in [
            ("steps", 60),
            ("minutes", 30),
            ("parallel", 4),
            ("share", 100),
        ] {
            if let Some(n) = c[k].as_u64() {
                if !(1..=max).contains(&n) {
                    return emit(json!({"note":format!("Choose {k} from 1 to {max}")}));
                }
                own[k] = json!(n)
            }
        }
        if next != self.cfg {
            self.preview.invalidate();
            self.commit(next)?;
        }
        Ok(())
    }
}
