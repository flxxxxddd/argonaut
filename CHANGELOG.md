# Changelog

The format is that of [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), the versions follow
[Semantic Versioning](https://semver.org).

## [Unreleased]

The engine was a part of the author's desktop shell before; here it is on its own.

### Added

- The engine: chats with servers of the Anthropic and the OpenAI protocol, tools, plans, questions, helpers, skills,
  memory, MCP, schedules, a fence around commands, web search, and the same chats on several computers.
- The sync server that keeps the sealed chats.
- A layer for what differs between systems. The engine compiles for macOS.

### Changed

For those who used it as a part of the shell:

- Folders are called `argonaut`. Who has `shell-ai` keeps it, and the shell and Argonaut then have the same chats.
- Skills of a project are in `.argonaut/skills`; `.shell-ai/skills` is read as well.
