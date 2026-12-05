# Ready Bug 🐞

A **local model manager** in the terminal: manage your local **Ollama**
and **ComfyUI** models from one Rust + ratatui TUI — and let other
projects depend on the `readybug` CLI for one shared ComfyUI instance
instead of each re-implementing setup.

See [DESIGN.md](DESIGN.md) for the full design.

## Status: v0.5.0 — the model-manager refocus

Until v0.4.0 this was an agent-first AI command center. The agent
features were retired on 2026-12-05 (Mel's call — for agentic use,
tools built by other people do it better) and are preserved on the
**`archive/agent-manager`** branch. What remains is the part that
earned its keep:

- **Models home screen**: Ollama auto-detection + installed model list
  (name, size, pull date), live header status for Ollama and the
  ComfyUI daemon.
- **Comfy screen (g)**: a headless ComfyUI daemon managed through
  comfy-cli in a dedicated workspace (`~/comfy/ReadyBug`, passed with
  `--workspace` on every command — your own comfy default is never
  touched). Install / launch / stop it from the app, link it to Comfy
  Desktop's shared model library (writes `extra_model_paths.yaml`),
  and browse every image/video model the scanner finds there.
  Duplicate files are flagged, never deleted — your files, your call.
- **CLI**: `readybug install` (idempotent bootstrap: Ollama, Python,
  comfy-cli, the shared workspace), `readybug doctor [--json]`,
  `readybug comfy status|launch|stop`. Bare `readybug` in a pipe
  prints usage and exits 2 — scripts never get a TUI.
- **Mouse support**: click to select on the Comfy model list, wheel
  scrolls, PageUp/PageDown pages through lists. Every keyboard
  shortcut works exactly as before.

Next up: the Ollama model browser (browse → pull/uninstall), then
GitHub Releases + the game-side bootstrap shim for a 1.0.

## Build & run

You need Rust (via rustup) and, for Ollama features, a running Ollama.

### Windows (one-time)

1. Install rustup from <https://rustup.rs> — its installer offers to
   install the Visual Studio prerequisites (C++ build tools) for you;
   accept that.
2. Reopen your terminal, check: `cargo --version`

### Arch Linux (one-time)

```bash
sudo pacman -S rustup base-devel
rustup default stable
```

### After cloning (both)

```powershell
cargo run              # debug build — fine for testing
```

```powershell
cargo build --release  # optimized build
.\target\release\readybug.exe   # Windows
./target/release/readybug         # Linux/macOS
```

First `cargo run` downloads the libraries and compiles everything
(a few minutes); after that only changed code rebuilds.

## The `readybug` CLI (for games & scripts)

It's ONE binary with two front doors: bare `readybug` opens the
app above; any subcommand is the CLI — the shared setup surface so
other programs (our text adventure games, future apps) never carry
their own copy of the install logic:

```bash
readybug                  # the app (in a terminal)
readybug install          # prerequisites (Ollama, Python 3.13, comfy-cli)
                          # + ComfyUI into the shared workspace + link the
                          # Comfy Desktop shared model library
readybug doctor           # what's present / missing (--json for machines)
readybug comfy status     # workspace, daemon, models (--json too)
readybug comfy launch     # start the ComfyUI daemon
readybug comfy stop       # stop it
```

Games depend on the `ready_bug` library for runtime questions and
shell out to the CLI commands for setup.

**Tips**

- Ollama must be running for model features
  (`http://localhost:11434`). Without it, Ready Bug says so plainly
  and the rest of the app still works.
- Set `OLLAMA_HOST` to point at another Ollama, and
  `READYBUG_MODEL_DIRS` to add extra ComfyUI model folders to the scan.
