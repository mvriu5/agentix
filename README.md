![Agentix — A canvas for Claude and Codex](docs/images/banner.png)

# Agentix

A native Windows app where coding agents answer on a **canvas instead of in a chat**. You type at the bottom. Claude or Codex writes text, charts, pictures and drawings onto the page, and changes them when you ask.

[Quick start](#quick-start) · [What agents can draw](#what-agents-can-draw) · [Working on the canvas](#working-on-the-canvas) · [Access and privacy](#access-and-privacy) · [How it works](#how-it-works)

Open [docs/index.html](docs/index.html) locally to try the English landing page. Its examples run in the browser without a build or an agent account. The [download page](docs/download.html) links to the Windows executable archive and experimental macOS source archive.

### Experimental macOS build

On a Mac with Xcode and stable Rust, run `bash macos.sh` in the project root. This builds `target/Agentix.app` for the host architecture and creates `target/Agentix-macOS.zip`. The app uses an ad hoc signature and is not notarized. The manual macOS workflow creates a test artifact without publishing it.

Rebuild the website archives from the project root in PowerShell after changes to the app.

```powershell
cargo build --locked --release
Compress-Archive -LiteralPath target/release/agentix.exe -DestinationPath docs/Agentix-Windows.zip -Force
tar -a -cf docs/Agentix-macOS-source.zip Cargo.toml Cargo.lock crates macos.sh
```

![A canvas made by Codex: a flight path with sliders for launch speed and angle, a sketch of the forces and a short explanation](docs/images/interactive.png)

*Both images show real replies, one from Claude and one from Codex. The interface is in German. Agents answer in the language you write in.*

## Quick start

Use Windows 11, stable Rust with the MSVC toolchain, and Visual Studio Build Tools with Desktop development with C++.

```powershell
git clone https://github.com/mvriu5/agentix.git
cd agentix
cargo run --release
```

Agentix runs the agents you already have, with your own account. You need at least one of them, signed in:

- **Claude** — [Claude Code](https://code.claude.com/docs), signed in with `claude auth login`.
- **Codex** — the Codex desktop app or a current CLI: `npm install -g @openai/codex@latest`, then `codex login`.

Choose the agent, its model and a working folder with the button at the bottom left.

## What agents can draw

| Block | Content |
| --- | --- |
| Text | Markdown with tables, lists, code and links |
| Chart | Line, area, bar, scatter, pie and donut charts that animate when they change |
| Function chart | Formulas with sliders that redraw the curve while you drag |
| Key figures | Large numbers with a trend |
| Image | Pictures from the web or from disk |
| Drawing | Diagrams and sketches as SVG |

Try "Show the world population since 1950 as an area chart" and then "Turn it into green bars". The second message changes the existing chart.

## Working on the canvas

Zoom out or pan to expose an empty area before asking for another block. Agentix looks for space in the visible canvas, including gaps beside earlier answers, and wraps below when needed. Each new block remembers its placement area across saves. Moving the camera alone leaves earlier blocks in place.

Click a block to select it, and your next message is about that block. Drag blocks by their title or grip, and resize them at the right edge. Canvases are saved automatically. The title at the top left switches between them.

| Key or mouse | Action |
| --- | --- |
| Enter / Shift + Enter | Send / new line |
| Mouse wheel, or drag an empty area | Move around |
| Ctrl + mouse wheel, Ctrl + +/− | Zoom |
| Ctrl + 0 | Reset the zoom |
| Ctrl + click | Select several blocks |
| Delete | Delete the selected blocks |
| Ctrl + Z / Ctrl + Y | Undo or redo, a whole reply at a time |
| Ctrl + N | New canvas |
| Esc | Clear the selection |

A message sent while the agent is working waits until the reply is finished.

## Access and privacy

- Both agents are set up to read files and search the web, not to change files.
- Claude only reads inside the working folder. **Codex runs in a read-only sandbox that can read the whole disk.**
- Each message sends the content of the current canvas to the agent you chose.
- Image links written by an agent load automatically. Addresses on your computer or local network are blocked.
- Canvases and settings are stored in `%APPDATA%\Agentix`. Set `AGENTIX_DATA` to use another folder. The CLIs also keep their usual session history.

## How it works

Agentix starts the CLI of the agent and gives it a [guide](crates/core/src/guide.md) with a few tags for adding, patching and removing blocks. The reply is parsed while it streams, so blocks appear as they are written.

| Crate | Purpose |
| --- | --- |
| [core](crates/core) | Canvas model, reply parser, Claude and Codex processes |
| [blocks](crates/blocks) | Draws Markdown, charts, key figures, images and SVG |
| [app](crates/app) | Window, canvas, input, menus and storage |

The interface is written in Rust with [GPUI](https://gpui.rs).

```powershell
cargo test --workspace
cargo run -p agentix-core --example ask -- claude "Your question"
cargo run -p agentix-blocks --example gallery -- lines
```

The bundled [Geist](https://github.com/vercel/geist-font) fonts are under the [SIL Open Font License](crates/app/fonts/Geist-LICENSE).
