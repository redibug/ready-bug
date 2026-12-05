# Ready Bug — Local Model Manager

*Design v2 — approved by Mel 2026-12-05. Supersedes the agent-first design (v0.1), which is preserved in git history and on the `archive/agent-manager` branch.*

## What Ready Bug is

A Rust terminal app for **managing local AI models** — Ollama and ComfyUI — and a **CLI/library dependency** for other projects that need one shared ComfyUI instance without re-implementing detection, installation, and daemon management.

Agents are retired. For agentic use, use tools built by other people.

## Principles

1. **Models are the product.** The home screen is your models, not a chat. Everything else is support.
2. **Local-first, files-you-own.** State is readable plain text (TOML / JSON) in one data directory. No database, no cloud account.
3. **Detect, don't ask.** If Ollama, ComfyUI, or a model folder exists on the machine, Ready Bug finds it. Manual paths are an override, never a requirement.
4. **One shared instance.** One ComfyUI daemon at :8188 and one Ollama at :11434 serve every consumer on the machine. Ready Bug installs and minds them; it never creates per-app silos.
5. **Text stays truth.** All status exists as text, so the app stays fully usable in any terminal and debuggable from plain terminal captures.

## What it does

### Ollama management (`ollama.rs`)

- Detect and list installed models; `/api/show` details per model.
- **MoE-aware fit badges**: total size *and* active working set, because a 35B MoE with 3B active fits where a dense 35B doesn't.
- Pull with streaming progress; delete.
- **Model browser**: browse the Ollama library (parsed from ollama.com, isolated + cached — fragility accepted), pull / uninstall from the browse pane.

### ComfyUI layer (`comfy.rs`)

- comfy-cli detection; shared workspace install at `~/comfy/ReadyBug` (Windows `C:/Users/<user>/comfy/ReadyBug`).
- GPU auto-detect so unattended installs pass the right flag (`--nvidia` / `--amd` / Apple / `--cpu`).
- Daemon launch / stop / health at :8188, with streaming action log.
- Model scanner over Comfy Desktop's shared location + the workspace + user-defined extra dirs; category filing; **duplicate warnings only** — dedupe is the user's responsibility.
- `extra_model_paths.yaml` writer linking Desktop's shared models into the daemon (refuses to write before install).
- Never `comfy set-default` — `--workspace` is passed on every comfy invocation.

### Setup (`setup.rs`)

Idempotent prerequisite installs (Ollama, Python 3.13, comfy-cli) per platform; every step re-verified after it runs. Re-running `install` on a healthy machine is a no-op.

### CLI (`cli.rs`) — the dependency surface

One binary. Bare `readybug` (or `readybug tui`) opens the TUI; any subcommand is the CLI; bare with no TTY prints usage + exit 2 so scripts never get a TUI in a pipe.

- `readybug install` — prereqs → comfy install (skipped if installed) → yaml link.
- `readybug doctor [--json]` — health report.
- `readybug comfy status|launch|stop [--json]`.
- `readybug --version`. Exit codes 0/1/2.

**Consumer contract:** a project checks for `readybug` (managed location → PATH, minimum version) → if missing, downloads it from GitHub Releases → runs `readybug install` → talks to :8188 / :11434. Never silently upgrade a working setup. The first app that needs the daemon installs/launches it; the rest find it already answering.

## What it deliberately does NOT do

- **No agents, no chat, no generation.** Ready Bug manages models and minds the daemon; consumers drive :8188 themselves with their own workflows. (Mel's ruling, 2026-12-05.)
- **No image/video model browser.** Civitai stays manual (browser-download to the correct folder). A Hugging Face route may come later; not in this scope.
- **No dedupe enforcement.** Warn, never delete on the user's behalf.

## Data layout

```
<data-dir>/                     # e.g. ~/.local/share/ready-bug (Linux)
  config.toml                   # endpoints, extra model dirs, ui prefs
  catalog-cache.json            # generated: Ollama library browse cache
```

(The agent-era `agents/`, `operator.md`, sessions, and outputs lived here too; they belong to the archive branch now.)

## TUI shape

- **Models (home)** — Ollama installed/browse panes + fit badges; Comfy scan summary.
- **Comfy** — daemon status, install / launch / stop, scan results + duplicate warnings, streaming log.
- Header: daemon health + GPU pick. Mouse support where the model screens use it.

## Versioning

- The strip-down ships as **0.5.0**.
- **1.0** is reserved for GitHub Releases publishing + the game-side bootstrap shim — the release that makes the dependency contract real.

## Build order (from approval)

1. Strip the agent layer from `main` (agents, chat, routing, avatars, `store.rs`); Models becomes home. Ship as 0.5.0.
2. Ollama model browser (browse → pull/uninstall).
3. GitHub Releases + bootstrap shim → 1.0.
4. Extra-dirs settings UI (env var until then).
