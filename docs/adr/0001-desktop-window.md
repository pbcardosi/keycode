# 0001: The desktop window is a native app that runs the agent

**Decision.** KeyCode's main interface is a native Rust window in `desktop/`. It
starts the TypeScript agent as a hidden child process and uses the existing
Remote Control WebSocket for everything in a conversation.

**Why.** KeyCode is a desktop app, not a terminal tool. Keeping one agent means
permissions, sessions, and tools behave the same everywhere.

**Consequences.**

- The window reads and writes `settings.json` and `credentials.json` itself,
  because the agent cannot start until a provider is configured.
- Provider presets still live in `src/providers/presets.ts`. The window embeds a
  generated copy, `desktop/presets.json`; T-P4 fails if they differ.
- Building the window needs Rust. The npm package is unchanged.
