#!/usr/bin/env python3
"""Writes crates/engine/src/known.json: what is known of models whose server lists them and says no more.

    scripts/known.py [api.json]    from https://models.dev, or from a file of it

models.dev is a list of models that is kept by many people, under the MIT license. The row of who makes a model counts;
without one it is what most servers say of it. A release begins with a look at what has changed here.
"""
import collections, json, pathlib, sys, urllib.request

OUT = pathlib.Path(__file__).resolve().parent.parent / "crates/engine/src/known.json"
# who makes models comes before who also sells those of others
MAKERS = """anthropic openai google xai deepseek moonshotai zai mistral minimax stepfun meta cohere perplexity inception xiaomi
volcengine tencent alibaba nvidia""".split()
LEVELS = ["none", "minimal", "low", "medium", "high", "xhigh", "max"]
# what a model of Anthropic does without a level, by its documentation
MEDIUM = {"claude-opus-5-6", "claude-opus-5-5", "claude-sonnet-5-6", "claude-haiku-5-5"}


def plain(name):
    name = name.rsplit("/", 1)[-1].split(":")[0].lower()
    # global.anthropic.claude-x is claude-x
    return name[name.index("claude-"):] if ".claude-" in name else name


def efforts(m):
    for o in m.get("reasoning_options") or []:
        if o["type"] == "effort":
            return tuple(l for l in LEVELS if l in (o.get("values") or []))
    return ()


def most(rows, what):
    seen = collections.Counter(v for v in map(what, rows) if v)
    # with as many votes the shorter one: a level too few hurts nobody
    return min(seen, key=lambda v: (-seen[v], len(v) if isinstance(v, tuple) else 0, v)) if seen else None


def row(name, rows):
    """`rows`: (who, model)"""
    made = next((m for who in MAKERS for w, m in rows if w == who), None)
    models = [made] if made else [m for _, m in rows]
    out = {}
    if levels := most(models, efforts):
        out["efforts"] = list(levels)
        if name.startswith("claude-"):
            out["default"] = "medium" if name in MEDIUM else "high"
    elif made and any(o["type"] == "budget_tokens" for o in made.get("reasoning_options") or []):
        out["budget"] = next(o.get("min") or 1 for o in made["reasoning_options"] if o["type"] == "budget_tokens")
    elif made and not made.get("reasoning"):
        out["thinks"] = False
    # only when nobody says that it sees: a picture that is not wanted is refused, one that is kept back is never missed
    takes = [t for _, m in rows if (t := (m.get("modalities") or {}).get("input"))]
    if takes and not any("image" in t for t in takes):
        out["blind"] = True
    for key in "context", "input", "output":
        if n := most(models, lambda m: (m.get("limit") or {}).get(key)):
            out[key] = n
    cost = (made or {}).get("cost") or {}
    if cost.get("input") is not None and cost.get("output") is not None:
        out["price"] = {k: cost[k] for k in ("input", "output", "cache_read", "cache_write") if cost.get(k) is not None}
    return out


def main():
    if len(sys.argv) > 1:
        data = json.loads(pathlib.Path(sys.argv[1]).read_text())
    else:
        ask = urllib.request.Request("https://models.dev/api.json", headers={"User-Agent": "argonaut"})
        data = json.load(urllib.request.urlopen(ask, timeout=60))
    found = collections.defaultdict(list)
    for who, p in sorted(data.items()):
        for name, m in sorted(p["models"].items()):
            if "text" in (m.get("modalities") or {}).get("output", ["text"]):
                found[plain(name)].append((who, m))
    rows = {name: r for name, rows in sorted(found.items()) if (r := row(name, rows)).keys() & {"efforts", "budget", "price"}}
    lines = [f"  {json.dumps(k)}: {json.dumps(v, separators=(',', ':'))}" for k, v in rows.items()]
    OUT.write_text("{\n" + ",\n".join(lines) + "\n}\n")
    print(f"{len(rows)} models, {sum('efforts' in r for r in rows.values())} with levels, "
          f"{sum('price' in r for r in rows.values())} with prices, {OUT.stat().st_size // 1024} KB")


main()
