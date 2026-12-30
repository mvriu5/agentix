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
.\windows\setup-tinyasr.ps1
Compress-Archive -LiteralPath target/release/agentix.exe,target/release/tinyasr,crates/app/brands/LobeHub-LICENSE.txt,crates/app/workbench/LICENSES.txt -DestinationPath docs/Agentix-Windows.zip -Force
$schemas = Get-ChildItem docs -Filter *.md | ForEach-Object { "docs/$($_.Name)" }
tar -a -cf docs/Agentix-macOS-source.zip Cargo.toml Cargo.lock crates macos.sh @schemas
```

![A canvas made by Codex: a flight path with sliders for launch speed and angle, a sketch of the forces and a short explanation](docs/images/interactive.png)

*Both images show real replies, one from Claude and one from Codex. The interface is in German. Agents answer in the language you write in.*

## Quick start

Use Windows 11, stable Rust with the MSVC toolchain, and Visual Studio Build Tools with Desktop development with C++.

```powershell
git clone https://github.com/mvriu5/agentix.git
cd agentix
.\windows\setup-tinyasr.ps1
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
| [Form](docs/form.md) | Text and number inputs, sliders, dropdowns, switches and preset buttons |
| [Grid and comparison](docs/grid.md) | Editable, sortable tables with calculated cells and side-by-side comparisons |
| [Kanban, timeline and calendar](docs/planning.md) | Move cards, check off milestones and explore dates |
| [Mind map and flowchart](docs/diagrams.md) | Fold branches and explore paths through a process |
| [Map](docs/map.md) | Offline itinerary with coordinates, schematic coasts and distances along supplied segments |
| [3D scene and simulation](docs/science.md) | Explore shaded solids, molecular bonds, custom profiles, orbits, pendulums and projectiles |
| [Widget](docs/widget.md) | Combine controls, calculations, graphics and animation with a JSON source preview |

Try "Show the world population since 1950 as an area chart" and then "Turn it into green bars". The second message changes the existing chart.

### Build a tool in the conversation

1. Ask for "A project estimator with a daily rate, a slider for working days, and a discount. Link the inputs to a total and chart."
2. Move the slider. [Data bindings](docs/bindings.md) recalculate locally. The saved canvas keeps both the formulas and the inputs.
3. Ask "Place the total to the right of the inputs, group them and keep the chart linked." [Layout commands](docs/spatial.md) move, resize, align, group or duplicate blocks. Select a group via its title or grip. Alt-click or Alt-drag targets just one member.
4. Ask "Give me a second scenario with a different daily rate." Use a separate input block for independent assumptions.

Widgets run a bounded set of declarative operations. Their code preview displays JSON. They cannot run shell commands, JavaScript or arbitrary HTML, read files or make network requests. Regular image blocks and the selected agent have separate access described below.

## Working on the canvas

- Select a block by its title or grip. The floating toolbar offers actions for that block. Select several to compare. AI actions send the selection directly and leave any pending composer text and attachments alone.
- On a numeric grid, **Diagramm** and **Summen** create linked views locally. Editing a cell updates those views without a model call. If no numeric column is recognized the agent handles the request. A chart created in the file explorer follows its current filter, grouping and metric. **Tabelle + Diagramm** imports an editable copy of up to 250 rows and 24 columns with a chart linked to the copy. Data links are invisible.
- Select the pencil and circle an area, or hold Shift+Alt while dragging. Choose **Bereich erklären** or dictate your question with the microphone on Windows. Review dictation and press Enter to send. For a loaded native image, the last marked rectangle is sent as an image crop. An image action without a mark sends the loaded image. Other blocks include the mark coordinates. In a gallery, use **Markierung anhängen** to review the crop before sending. PDFs can attach the rendered page or insert selected text with its page number.
- Shift-click empty space to set a destination for the first new block. Escape clears the destination and selection.

- Click the map button at the bottom right to show or hide the overview. Click a block on the map to move there. The camera follows off-screen changes until you pan or zoom manually.
- Open the bottom-left view menu to fit all blocks or focus a selection. Presentation starts at the last selected block or the first block in reading order. Use the arrow keys or Space to navigate. Escape restores your view.
- Export all blocks or a selection as a document. HTML includes local search, collapsible sections and sortable tables. PDF and PNG require a local Chrome or Edge installation. The document reflows blocks and shows data for complex interactive views. It includes loaded images and resolved values. Review the file before sharing.
- For an ambiguous decision the agent can offer two or three variants. Hover over an option to highlight its preview blocks. Click to keep the chosen design, update linked values, and hide both the alternatives and the picker. Undo restores the choices. Hidden blocks remain in the saved document and agent context, and are omitted from presentations and exports. A live block can read a scalar at a JSON Pointer from a public HTTPS endpoint. Check the URL, then refresh once or start periodic updates. Pause stops polling. The last value is saved on the canvas and may be included in agent context.
- On Windows, click the microphone to dictate German locally with [TinyASR](https://github.com/dkaraush/tinyasr). Click again to finish. Review and send the draft yourself. Keep the bundled tinyasr folder next to the executable. For a debug build run `windows\setup-tinyasr.ps1 target\debug`.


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

You can send follow-ups while agents work. Agentix immediately forwards text to the active Codex or Claude streams. When a larger team, new attachments, a provider change or a closed stream requires a fresh turn, Agentix stops the old streams, keeps the current canvas and starts the next turn immediately. A provider switch starts with the new request and canvas only. Demo playback and recovery after delivery failures can still use the queue.

Open the agent menu to select a model and adjust reasoning effort. Agentix remembers this choice for each model and provider. Auto uses the provider default. Changes apply to the next run.

## Web preview

Click a web link to open a private preview drawer. Use the toolbar to navigate, copy the address, expand the panel or open the page in your system browser. An `iframe` block shows its HTTPS source and waits for a click before loading a sandboxed frame on the canvas. Some sites block embedding. Ordinary links open in the preview drawer. The preview uses WebView2 on Windows and WebKit on macOS. Web content can make network requests. Only open sources you trust.

## Access and privacy

- Both agents are set up to read files and search the web, not to change files.
- Claude only reads inside the working folder. **Codex runs in a read-only sandbox that can read the whole disk.**
- Each message sends the content of the current canvas to the agent you chose.
- Image links written by an agent load automatically. Addresses on your computer or local network are blocked.
- Canvases and settings are stored in `%APPDATA%\Agentix`. Set `AGENTIX_DATA` to use another folder. The CLIs also keep their usual session history.

The Codex and Claude icons are bundled from [Lobe Icons](https://github.com/lobehub/lobe-icons) under the [MIT license](crates/app/brands/LobeHub-LICENSE.txt).

## How it works

Agentix starts the CLI of the agent and gives it a [guide](crates/core/src/guide.md) with a few tags for adding, patching and removing blocks. The reply is parsed while it streams, so blocks appear as they are written.

| Crate | Purpose |
| --- | --- |
| [core](crates/core) | Canvas model, reply parser, Claude and Codex processes |
| [blocks](crates/blocks) | Native views, interactive controls, simulations and widget rendering |
| [app](crates/app) | Window, canvas, input, menus and storage |

The interface is written in Rust with [GPUI](https://gpui.rs).

```powershell
cargo test --workspace
cargo run -p agentix-core --example ask -- claude "Your question"
cargo run -p agentix-blocks --example gallery -- lines
```

The bundled [Geist](https://github.com/vercel/geist-font) fonts are under the [SIL Open Font License](crates/app/fonts/Geist-LICENSE).

### Interactive canvas

Ask for a responsive mockup, a quiz, an editable document or a dashboard. The [tool schema](docs/tools.md) describes the component library, shared state and cross-block actions. Edit tools directly on the canvas. Drag a header to move a tool or collapse it to a compact card. Follow-up prompts stay in the composer until you send them.

- Shift-drag from empty space to select several blocks. Shift-Alt-drag over a block to mark a region for chat. Double-click a chart point or scene object to reference it.
- Shift-Ctrl-drag (Shift-Cmd on macOS) from one block to a compatible tool for an optional hidden binding. Tool targets receive the source data in `input`. Use the selection toolbar to add a local comment, then press Enter.
- Drop files or choose **+**. Markdown, text and JSON are stored inline (500 KB maximum). Imported assets are local copies (128 MB per file, 256 MB per batch, 32 files). Exported HTML excludes the local assets. Canvas text, file names, summaries and drawn marks may be included in the model context when you send a message. Local block comments are excluded from the generated prompt.
- PDF summaries are extracted sentences with page links for the first 60 pages. Scans require embedded text. XLSX reads cell values and cached results, without recalculating formulas. Image analysis measures dimensions, brightness and dominant colors. Media decoding depends on system codecs. Waveforms and local German transcription (Windows with TinyASR) accept media up to 48 MB. Use self-contained GLB or OBJ geometry.

The editor loads packaged dependencies offline. Rebuild vendor.js by installing three@0.180.0, pdfjs-dist@5.4.624, fflate@0.8.2, esbuild@0.25.11, marked@16.4.1 and dompurify@3.3.3 into a scratch directory. Copy crates/app/workbench/vendor-entry.js there and run `npx esbuild vendor-entry.js --bundle --minify --global-name=Kit --outfile=vendor.js`. Copy the bundle and both minified PDF.js modules from pdfjs-dist/build into crates/app/workbench. Keep LICENSES.txt in sync.

### Sidebar and agent controls

Click the sidebar icon or press Ctrl+B (Cmd+B on Mac) to show saved canvases. The sidebar starts closed. Click the profile at the bottom for Settings and Integrations. Profiles are local collections of read-only public data connections. A connection adds a live block with a copy of the URL and JSON pointer. Start polling explicitly on the card. Only use public HTTPS JSON endpoints without credentials, query strings or fragments. The GitHub preset accepts a public owner/repository. An existing card keeps its configuration across profile changes.

Use Ctrl+V or Cmd+V to attach up to four clipboard images. Thumbnails can be removed before sending. Attachments are sent with the next prompt to the selected provider. Type / for tool suggestions or @ to reference a canvas block. Follow-up suggestions are editable drafts.

By default Agentix estimates the work for new requests and follow-ups locally. It uses one to four sessions of the selected model based on lists and enumerated outputs in German and English. Sentence count and selection size alone do not start extra sessions. The estimate can be imperfect. A small follow-up can update an existing team without interrupting its work. Numbered cursors show active sessions. Each session receives the canvas context, request and attachments, which can increase quota usage. Turn off **Agentenzahl automatisch wählen** in the agent menu to start solo.

Automatic teams can edit existing blocks. When the selection is large enough, Agentix assigns each selected block to one agent up front. Otherwise the first agent to edit a block owns it for that turn. Stop and undo apply to the team together.

For an explicit split, type `/parallel Task A | Task B` on any canvas. Both sessions receive the canvas context and attachments. Parallel turns create new blocks with separate IDs. Stopping cancels both sessions and one undo reverts their combined work.

The globe uses public-domain Natural Earth land geometry distributed by world-atlas 2.0.2. The offline land.json contains the land-110m MultiPolygon coordinates rounded to three decimal places via topojson-client 3.1.0.
