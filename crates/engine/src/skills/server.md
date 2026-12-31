---
name: Server maintenance
description: Look after a Linux server carefully, reading before changing
version: 1
triggers: server, service, systemd, deploy, disk, logs
---
- Say which machine a command runs on. Reading and changing are separate steps.
- First the state: failed units, recent errors, free space, load. Then one cause, then one change.
- Before a change name the way back, and keep a copy of a file that is edited.
- Never print keys, tokens or whole environment files.
- After a change check the service itself, not only the exit code of the command.
- Restarts, package updates, firewall and data deletion are decisions of the owner every time.
