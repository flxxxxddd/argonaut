# argonaut-sync

The other end of "the same chats on my computers" of Argonaut. It keeps sealed boxes and tells
the computers of a user when one of them has changed something. It cannot open the boxes: the key
is made on the first computer and goes to the others in a code that the user copies.

It is one program with one SQLite file. The rules of the API are those of the xvii services.

## Run it

```sh
ARGONAUT_SYNC_INVITE=$(openssl rand -hex 16) DATA_DIR=./data cargo run --release -p argonaut-sync
docker build -t argonaut-sync -f apps/sync/Dockerfile . && docker run -p 8080:8080 -v sync:/data -e ARGONAUT_SYNC_INVITE=… argonaut-sync
```

It speaks plain HTTP and belongs behind something that does TLS: Argonaut only talks to `https`
addresses, and to this computer.

| variable | |
|---|---|
| `ARGONAUT_SYNC_INVITE` | who knows it may make a space. Joining an existing one needs only the code |
| `ARGONAUT_SYNC_OPEN` | `1` lets everybody make one. One of the two has to be set |
| `DATA_DIR` | where `sync.db` is, `data` by default |
| `PORT` | 8080 |
| `ARGONAUT_SYNC_BOX_MB` | the largest box, 32 |
| `ARGONAUT_SYNC_SPACE_MB` | all boxes of one space, 2048 |
| `ARGONAUT_SYNC_BOXES` | how many a space has, 50000 |

A backup is a copy of `sync.db`, made with `sqlite3 sync.db ".backup copy.db"`. After one was put
back run `argonaut-sync restored` before the start: then every computer looks at everything again
and gives back what the copy does not have yet.

## What it knows

The number of boxes, their sizes, when they change, and from which addresses. A box is called by a
letter for its kind (`c` a chat, `f` an attachment, `d` a computer) and a hash that needs the key.
It does not know names, titles, words, files or who the user is.

## API

Errors look like `{"error":{"code","message","details"}}`. All but the first three need
`Authorization: Bearer TOKEN`; the server has only the hash of the token.

| | |
|---|---|
| `GET /healthz` | is the store there |
| `GET /api/v1/meta` | version and limits |
| `POST /api/v1/spaces` | `{id, token_hash, invite}` makes a space |
| `GET /api/v1/spaces/ID` | `{epoch, seq, bytes, boxes, limit}` |
| `DELETE /api/v1/spaces/ID` | erases it with everything in it |
| `GET …/changes?after=N&wait=S` | `{epoch, seq, more, boxes: [{id, rev, seq, size}]}`, waits up to 50 s for news |
| `GET …/boxes/BOX` | the box, its revision in `ETag` |
| `PUT …/boxes/BOX` | needs `If-Match: "REV"`, `"0"` for a new one. `409` tells the revision that is there |
| `DELETE …/boxes/BOX` | for attachments of a chat that is gone. A deleted chat is a sealed box that says so |
